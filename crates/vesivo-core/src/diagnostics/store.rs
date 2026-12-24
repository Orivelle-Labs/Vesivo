use super::*;

const DAY: i64 = 86_400_000;
pub(super) const MAX_AGE: i64 = 7 * DAY;
const LIMIT: usize = 500;
const BYTES: usize = 2_000_000;
const PREFS: &str = "diagnostics.preferences.v1";
const PREFIX: &str = "diagnostics.record:";
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Preferences {
    enabled: bool,
    days: u8,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            days: 7,
        }
    }
}
impl Service {
    pub(crate) fn restore_diagnostic(&self) -> Result<()> {
        let Some(session) = self.connection["sessionId"].as_str() else {
            return Ok(());
        };
        if self.verified_connection()
            || matches!(
                s(&self.connection["oauthState"]),
                "disconnected" | "cancelled"
            )
        {
            return Ok(());
        }
        let marker = self.get("diagnostics.failure", V::Null)?;
        if marker.get(0) != Some(&json!(sha256(session))) {
            return Ok(());
        }
        let scope = self.diagnostic_scope(Some(""))?;
        let prefs = self.diagnostic_preferences()?;
        if let Some(r) = self
            .diagnostic_records(&scope, prefs.days)?
            .into_iter()
            .find(|r| marker[1] == r.id.to_string())
        {
            self.diagnostics
                .current
                .replace(Some((session.to_owned(), r, true)));
        }
        Ok(())
    }
    fn diagnostic_preferences(&self) -> Result<Preferences> {
        let prefs: Preferences =
            serde_json::from_value(self.get(PREFS, json!(Preferences::default()))?)?;
        if !matches!(prefs.days, 1 | 3 | 7) {
            return Err(safe_error("storage"));
        }
        Ok(prefs)
    }
    // The private index separates confirmed owners from the pre-login history.
    // No owner, session or scope identifier is part of a record or export.
    fn diagnostic_scope(&self, verified_key: Option<&str>) -> Result<String> {
        let key = match verified_key {
            Some(key) => key.to_owned(),
            None if self.verified_connection() => self.active_key()?,
            None => String::new(),
        };
        Ok(digest(&json!([
            "local-diagnostics-v1",
            self.profile_instance,
            key
        ])))
    }
    fn prune_diagnostics(&self, days: u8) -> Result<()> {
        let cutoff = self.now().saturating_sub(days as i64 * DAY);
        self.db.execute(
            "DELETE FROM settings WHERE key GLOB 'diagnostics.record:*' AND key < ?",
            [format!("{PREFIX}{:016}:", cutoff.saturating_add(1))],
        )?;
        // Include the private index in the byte budget. The ceiling applies to
        // all profiles together, even when a previous account is signed out.
        self.db.execute(
            "DELETE FROM settings WHERE rowid IN (
            SELECT id FROM (SELECT rowid AS id, row_number() OVER w AS seq,
              sum(length(CAST(value AS BLOB))+length(key)) OVER w AS total
              FROM settings WHERE key GLOB 'diagnostics.record:*'
              WINDOW w AS (ORDER BY key DESC ROWS UNBOUNDED PRECEDING))
            WHERE seq > ? OR total > ?)",
            params![LIMIT, BYTES],
        )?;
        Ok(())
    }
    fn clear_call_diagnostics(&self, through: i64) -> Result<()> {
        // Model errors may also be attached to an unreported usage record.
        // Remove only the diagnostic fields, preserving its accounting data.
        self.db.execute(
            "UPDATE agent_calls SET usage_json=json_remove(usage_json,
                 '$.apiLocalDiagnostic','$.diagnosticCode','$.httpDiagnostic')
             WHERE created_ms<=? AND (json_type(usage_json,'$.apiLocalDiagnostic') IS NOT NULL
                 OR json_type(usage_json,'$.diagnosticCode') IS NOT NULL
                 OR json_type(usage_json,'$.httpDiagnostic') IS NOT NULL)",
            [through],
        )?;
        Ok(())
    }
    pub(crate) fn cleanup_diagnostics(&self) {
        if self.now() < self.diagnostics.next_cleanup.get() {
            return;
        }
        self.diagnostics
            .next_cleanup
            .set(self.now().saturating_add(3_600_000));
        if let Ok(prefs) = self.diagnostic_preferences() {
            let _ = self.prune_diagnostics(prefs.days);
            let _ = self.clear_call_diagnostics(self.now().saturating_sub(prefs.days as i64 * DAY));
            self.expire_temporary(prefs.days);
            if self.diagnostics.current.borrow().is_none()
                && self.diagnostics.auth.borrow().is_none()
            {
                let _ = self
                    .db
                    .execute("DELETE FROM settings WHERE key='diagnostics.failure'", []);
            }
        }
    }
    fn expire_temporary(&self, days: u8) {
        let cutoff = self.now().saturating_sub(days as i64 * DAY);
        if self
            .diagnostics
            .current
            .borrow()
            .as_ref()
            .is_some_and(|(_, r, _)| r.start_ms <= cutoff)
        {
            self.diagnostics.current.take();
        }
    }
    pub(super) fn save_diagnostic(&self, r: &Record, owner: &str, replaces: Option<Uuid>) -> bool {
        // Never promote a logging problem into an authorization or task failure.
        let save = || -> Result<bool> {
            let prefs = self.diagnostic_preferences()?;
            if !prefs.enabled {
                return Ok(false);
            }
            let scope = self.diagnostic_scope(Some(owner))?;
            let key = |id| format!("{PREFIX}{:016}:{scope}:{id}", r.start_ms);
            if let Some(old) = replaces {
                self.db
                    .execute("DELETE FROM settings WHERE key=?", [key(old)])?;
            }
            self.db.execute(
                "INSERT INTO settings(key,value) VALUES (?,?)",
                params![key(r.id), serde_json::to_string(r)?],
            )?;
            self.prune_diagnostics(prefs.days)?;
            Ok(true)
        };
        self.atomic(save).unwrap_or(false)
    }
    fn diagnostic_records(&self, scope: &str, days: u8) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(
            "SELECT key,value FROM settings WHERE key GLOB ? AND key>=?
             AND length(CAST(value AS BLOB))<=8192 ORDER BY key DESC LIMIT ?",
        )?;
        let cutoff = self.now().saturating_sub(days as i64 * DAY);
        let mut rows = query.query(params![
            format!("{PREFIX}*:{scope}:*"),
            format!("{PREFIX}{cutoff:016}:"),
            LIMIT
        ])?;
        let mut records = vec![];
        while let Some(row) = rows.next()? {
            let text: String = row.get(1)?;
            // Reconstruct from the typed schema. A damaged row must never be
            // delivered verbatim or hide other usable records.
            if let Ok(r) = serde_json::from_str::<Record>(&text)
                && r.start_ms > cutoff
                && (1..=16).contains(&r.steps.len())
                && row.get::<_, String>(0)?
                    == format!("{PREFIX}{:016}:{scope}:{}", r.start_ms, r.id)
            {
                records.push(r);
            }
        }
        Ok(records)
    }
    pub(crate) fn clear_diagnostics(&self, reset: bool) -> Result<()> {
        self.db.execute("DELETE FROM settings WHERE key GLOB 'diagnostics.record:*' OR key='diagnostics.failure'",[])?;
        self.clear_call_diagnostics(i64::MAX)?;
        if reset {
            self.db
                .execute("DELETE FROM settings WHERE key=?", [PREFS])?;
        }
        self.diagnostics.current.take();
        self.diagnostics.retry.take();
        Ok(())
    }
    fn diagnostics_view(&self) -> Result<V> {
        let prefs = self.diagnostic_preferences()?;
        self.expire_temporary(prefs.days);
        let scope = self.diagnostic_scope(None)?;
        let records = self.diagnostic_records(&scope, prefs.days)?;
        let generation = self
            .diagnostics
            .generation
            .get()
            .unwrap_or_else(Uuid::new_v4);
        self.diagnostics.generation.set(Some(generation));
        let version = digest(&json!([
            scope,
            self.connection["sessionId"],
            prefs,
            generation
        ]));
        let mut views = records.iter().map(Record::view).collect::<Vec<_>>();
        if let Some(id) = self.current_diagnostic_id()
            && let Some((_, r, false)) = self.diagnostics.current.borrow().as_ref()
            && r.id == id
            && !records.iter().any(|r| r.id == id)
        {
            let mut view = r.view();
            view["temporary"] = json!(true);
            views.insert(0, view);
        }
        Ok(json!({"settings":prefs,"version":version,"records":views}))
    }
    pub(crate) fn diagnostics_handle(&self, method: &str, p: &V) -> Result<V> {
        if !valid_diagnostic_request(method, p) {
            return Err(safe_error("validation"));
        }
        if method == "diagnostics.list" {
            return self.diagnostics_view().or_else(|error| {
                if let Some(id) = self.current_diagnostic_id()
                    && let Some((_, r, _)) = self.diagnostics.current.borrow().as_ref()
                    && r.id == id
                {
                    let mut view = r.view();
                    view["temporary"] = json!(true);
                    return Ok(json!({"unavailable":true,"records":[view]}));
                }
                Err(error)
            });
        }
        if method == "diagnostics.export" {
            let view = self.diagnostics_handle("diagnostics.list", &json!({}))?;
            let record = items(&view["records"])
                .iter()
                .find(|v| v["id"] == p["id"])
                .ok_or_else(|| safe_error("conflict"))?;
            return Ok(json!({"summary":record["summary"]}));
        }
        let view = self.diagnostics_view()?;
        if p["version"] != view["version"] {
            return Err(safe_error("conflict"));
        }
        self.atomic(|| {
            if method == "diagnostics.clear" {
                self.clear_diagnostics(false)?;
            } else {
                self.set(PREFS, &json!({"enabled":p["enabled"],"days":p["days"]}))?;
                let days = n(&p["days"]);
                self.prune_diagnostics(days as u8)?;
                self.clear_call_diagnostics(self.now().saturating_sub(days * DAY))?;
            }
            // Replaying a successful clear cannot erase records added later,
            // even if the local settings are identical.
            self.diagnostics.generation.set(None);
            self.diagnostics_view()
        })
    }
}

pub fn valid_diagnostic_request(method: &str, params: &V) -> bool {
    let Some(p) = params.as_object() else {
        return false;
    };
    let version = s(&params["version"]);
    let cas = version.len() == 64 && version.bytes().all(|b| b.is_ascii_hexdigit());
    match method {
        "diagnostics.list" => p.is_empty(),
        "diagnostics.configure" => {
            p.len() == 3
                && cas
                && params["enabled"].is_boolean()
                && matches!(params["days"].as_u64(), Some(1 | 3 | 7))
        }
        "diagnostics.clear" => p.len() == 2 && cas && params["confirm"] == true,
        "diagnostics.export" => {
            p.len() == 2
                && params["confirm"] == true
                && Uuid::parse_str(s(&params["id"])).is_ok_and(|id| id.to_string() == params["id"])
        }
        _ => false,
    }
}
