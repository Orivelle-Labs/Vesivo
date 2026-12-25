//! A proposed app has its own CLI home and an unverified connection. The old
//! binding stays active in storage (but cannot be used) until confirmation.
//! Persist the selection and its rollback target together, never move a CLI
//! directory or copy credentials across profiles.
use super::*;
use connection::{binding, initial, refresh_metadata, tool_permissions};
use preparation::managed;
use uuid::Uuid;

pub(super) enum SelectionEnd {
    Cancelled,
    SameApp,
    Failed,
    BothBearer,
}

fn slot(c: &V) -> Result<Option<Uuid>> {
    let Some(value) = c.get("cliSlot") else {
        return Ok(None);
    };
    let id = Uuid::parse_str(s(value)).map_err(|_| safe_error("storage"))?;
    if id.is_nil() || id.to_string() != s(value) {
        return Err(safe_error("storage"));
    }
    Ok(Some(id))
}

fn private(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o777 != 0o700 {
        return Err(safe_error("storage"));
    }
    Ok(())
}

// Also used by the interrupted account-creation journal, before the new
// configInstance and activeKey have been published.
pub(crate) fn pending_instance(c: &V, active: &V) -> Result<V> {
    let Some(old) = c.get("previousConnection") else {
        if slot(c)?.is_some() && c["cliSlot"] != *active {
            return Err(safe_error("storage"));
        }
        return Ok(active.clone());
    };
    if slot(c)?.is_none()
        || c["cliSlot"] == *active
        || old.get("previousConnection").is_some()
        || (slot(old)?.is_some() && old["cliSlot"] != *active)
        || old["profile"] != PROFILE
        || c["profile"] != PROFILE
        || old["profileInstance"] != c["profileInstance"]
        || old["independentStorageAccepted"] != true
        || c["independentStorageAccepted"] != true
        || old["identityState"] != "unverified"
        || old["configState"] != "ready"
        || old["oauthState"] != "needs_authorization"
        || old["dpopFailure"] != "issuance"
        || old["bearerIssued"] != true
        || !app_id(&old["authorizationApp"])
        || c["identityState"] == "verified"
        || c["creationStarted"] != true
        || !uuid(&c["attemptId"])
        || c["attemptId"] == old["attemptId"]
        || (c["configState"] == "ready"
            && (!app_id(&c["authorizationApp"])
                || c["authorizationApp"] == old["authorizationApp"]))
    {
        return Err(safe_error("storage"));
    }
    Ok(c["cliSlot"].clone())
}

impl Service {
    pub(super) fn cli_slot(&self) -> Result<Option<Uuid>> {
        slot(&self.connection)
    }
    pub(super) fn replacing_app(&self) -> bool {
        self.connection.get("previousConnection").is_some()
    }
    pub(super) fn binding_instance(&self) -> &str {
        if self.replacing_app() {
            s(&self.connection["cliSlot"])
        } else {
            &self.config_instance
        }
    }
    pub(super) fn validate_app_selection(&self) -> Result<()> {
        let instance = pending_instance(&self.connection, &json!(self.config_instance))?;
        if self.replacing_app() && self.connection["identityState"] == "awaiting_confirmation" {
            let b = &self.connection["pendingBinding"];
            if b["configInstance"] != instance || !self.candidate_matches(&b["appId"]) {
                return Err(safe_error("storage"));
            }
        }
        Ok(())
    }
    fn checked_directory(&self, selection: Option<Uuid>) -> Result<PathBuf> {
        for path in [
            self.root.join("external"),
            self.root.join("external/v1"),
            self.feishu_root(),
        ] {
            private(&path)?;
        }
        let base = feishu_directory(&self.root, selection);
        if selection.is_some() {
            private(&base)?;
        }
        private(&base.join("config"))?;
        Ok(base)
    }
    pub(super) fn selected_directory(&self) -> Result<PathBuf> {
        self.checked_directory(self.cli_slot()?)
    }
    pub(super) fn bearer_recovery(&self) -> Option<&'static str> {
        let c = &self.connection;
        if self.replacing_app()
            || self.dpop_failure() != Some("issuance")
            || !app_id(&c["authorizationApp"])
            || !(c["bearerIssued"] == true || self.current_bearer_failure())
        {
            return None;
        }
        Some(if c["multipleBearer"] == true {
            "multiple"
        } else {
            match s(&c["replacementResult"]) {
                "same" => "same",
                "failed" => "failed",
                _ => "single",
            }
        })
    }
    pub(super) fn candidate_matches(&self, app: &V) -> bool {
        self.replacing_app()
            && app_id(app)
            && app == &self.connection["authorizationApp"]
            && app != &self.connection["previousConnection"]["authorizationApp"]
    }
    pub(super) fn candidate_configured(&self) -> bool {
        self.config_path()
            .and_then(|path| managed(&path))
            .is_ok_and(|c| {
                c["apps"][0]["dpopMode"] == dpop_mode(&self.connection)
                    && self.candidate_matches(&c["apps"][0]["appId"])
            })
    }
    fn original_matches(&self, c: &V) -> Result<bool> {
        let dir = self.checked_directory(slot(c)?)?;
        let config = managed(&dir.join("config/config.json"))?;
        let b = self.binding()?;
        Ok(config["apps"][0]["appId"] == c["authorizationApp"]
            && config["apps"][0]["dpopMode"] == dpop_mode(c)
            && (b.is_null() || b["appId"] == c["authorizationApp"]))
    }
    pub(super) fn start_replacement(&mut self, strict: bool) -> Result<()> {
        self.running_connection()?;
        if !matches!(self.bearer_recovery(), Some("single" | "same" | "failed"))
            || self.connection_busy()
            || !self.original_matches(&self.connection)?
        {
            return fail("conflict", "原应用或授权状态已变化，请核对当前连接。");
        }
        let id = Uuid::new_v4();
        let dir = feishu_directory(&self.root, Some(id));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let mut next = initial(&self.profile_instance);
        select_login_policy(&mut next, strict);
        let mut original = self.connection.clone();
        // The same-app notice describes a single choice. Returning from a
        // later choice must not make it look as though it was the same app.
        if original["replacementResult"] == "same" {
            remove(&mut original, "replacementResult");
        }
        original["bearerIssued"] = json!(true);
        next["previousConnection"] = original;
        next["cliSlot"] = json!(id);
        next["independentStorageAccepted"] = json!(true);
        next["creationStarted"] = json!(true);
        next["attemptId"] = json!(self.id());
        next["sessionId"] = json!(self.id());
        next["configState"] = json!("preparing");
        next["oauthState"] = json!("polling");
        self.stop();
        let result = (|| {
            for name in [
                "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
            ] {
                fs::DirBuilder::new().mode(0o700).create(dir.join(name))?;
            }
            self.running_connection()?;
            pending_instance(&next, &json!(self.config_instance))?;
            self.atomic(|| {
                self.set("connection", &next)?;
                self.bump()
            })
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(dir);
            return Err(e);
        }
        self.connection = next;
        self.auth_begin(Operation::Authorize);
        self.schedule_connection(self.now(), Action::Provision { recovering: false });
        self.host
            .emit(json!({"event":"state","snapshot":self.snapshot()?}));
        Ok(())
    }

    pub(super) fn return_to_original(&mut self, outcome: SelectionEnd) -> Result<()> {
        self.validate_app_selection()?;
        let Some(id) = self.cli_slot()?.filter(|_| self.replacing_app()) else {
            return Err(safe_error("storage"));
        };
        let attempt = self.connection["attemptId"].clone();
        let mut original = self.connection["previousConnection"].clone();
        match outcome {
            SelectionEnd::Cancelled => (),
            SelectionEnd::SameApp => original["replacementResult"] = json!("same"),
            SelectionEnd::BothBearer => {
                original["multipleBearer"] = json!(true);
                original["reason"] =
                    json!("两个飞书应用均未取得绑定本机的登录凭据。请联系飞书支持核对签发情况。");
            }
            SelectionEnd::Failed => {
                original["replacementResult"] = json!("failed");
                original["reason"] = json!("新应用登录未完成，已返回原应用。");
            }
        }
        if matches!(outcome, SelectionEnd::BothBearer | SelectionEnd::Failed) {
            // A failed selection must never borrow the previous diagnostic,
            // even if the latest report is unavailable or has been cleared.
            original["sessionId"] = self.connection["sessionId"].clone();
        }
        self.stop();
        self.atomic(|| {
            self.set("connection", &original)?;
            self.bump()
        })?;
        self.connection = original;
        if self.current_diagnostic_id().is_none() {
            self.forget_diagnostic_context();
            let _ = self.restore_diagnostic();
        }
        // Only after persisting the rollback, discard this abandoned, unique
        // candidate. Never log out or delete the application on Feishu.
        let _ = self.host.call(
            "credential",
            json!({"operation":"delete","attemptId":attempt}),
        );
        if let Ok(dir) = self.checked_directory(Some(id)) {
            let _ = fs::remove_dir_all(dir);
        }
        self.host
            .emit(json!({"event":"state","snapshot":self.snapshot()?}));
        Ok(())
    }

    pub(super) fn confirm_replacement(&mut self) -> Result<()> {
        self.running_connection()?;
        self.validate_app_selection()?;
        let b = self.connection["pendingBinding"].clone();
        if self.connection_busy()
            || self.connection["identityState"] != "awaiting_confirmation"
            || !verified_feishu_protection(&self.connection)
            || !self.candidate_matches(&b["appId"])
            || !valid_id(&b["userOpenId"], "ou_")
            || s(&b["tenantId"]).is_empty()
            || !self.original_matches(&self.connection["previousConnection"])?
        {
            return fail(
                "conflict",
                "应用选择或本人身份已变化，请返回原应用重新核对。",
            );
        }
        // This confirmation may arrive after a restart. Do not rely on the
        // cached status or on an app-specific Open ID across applications.
        if !self.candidate_configured() {
            return fail("auth", "应用配置已变化，无法切换。请返回原应用重新核对。");
        }
        let verified = self.identify_login(b["userOpenId"].as_str())?;
        self.running_connection()?;
        let data = &verified["data"];
        if verified["ok"] != true
            || bearer(data) != bearer(&self.connection["refresh"])
            || binding(data, self.binding_instance()) != b
            || !self.candidate_configured()
        {
            return fail("auth", "无法确认当前应用的登录凭据和本人身份，未切换应用。");
        }
        let key = binding_key(&b)?;
        let mut next = self.connection.clone();
        for k in [
            "previousConnection",
            "pendingBinding",
            "pendingIndependentConfirmation",
            "authorizationApp",
        ] {
            remove(&mut next, k);
        }
        next["identityState"] = json!("verified");
        next["accountAlias"] = json!(format!("account-{}", &key[..12]));
        next["refresh"] = refresh_metadata(data);
        next["scopeGranted"] = data["scopes"].clone();
        next["scopeMissing"] = tool_permissions(&next["scopeGranted"]);
        next["oauthState"] = json!(if items(&next["scopeMissing"]).is_empty() {
            "complete"
        } else {
            "partial"
        });
        next["reason"] = V::Null;
        self.stop();
        self.confirm_store(&key, &b)?;
        self.running_connection()?;
        self.atomic(|| {
            self.revoke_all(None)?;
            self.set("paused", &json!(true))?;
            self.aset("enabled", &json!(false))?;
            self.set("activeKey", &json!(key))?;
            self.set("configInstance", &b["configInstance"])?;
            self.set("connection", &next)?;
            self.bump()
        })?;
        self.paused = true;
        self.config_instance = s(&b["configInstance"]).to_owned();
        self.connection = next;
        self.forget_diagnostic_context();
        self.host
            .emit(json!({"event":"state","snapshot":self.snapshot()?}));
        Ok(())
    }
}
