//! The pending recovery value is private to the native credential bridge.
//! A missing, malformed or "begin_started" value is never authorization to
//! start a second remote application registration.
use super::*;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProfilePolicy {
    Check,
    Configure,
    Exchange,
    Rollback,
}

pub(super) fn managed(path: &Path) -> Result<V> {
    let file = crate::platform::open_private_file(path)?;
    if file.metadata()?.len() > 262144 {
        return Err(safe_error("storage"));
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(262145).read_to_end(&mut bytes)?;
    if bytes.len() > 262144 {
        return Err(safe_error("storage"));
    }
    let config: V = serde_json::from_slice(&bytes)?;
    let app = &config["apps"][0];
    if items(&config["apps"]).len() != 1
        || app["name"] != "vesivo"
        || !app_id(&app["appId"])
        || config
            .get("currentApp")
            .is_some_and(|v| v != "" && v != "vesivo")
    {
        return Err(safe_error("storage"));
    }
    Ok(config)
}
fn allowed(v: &V, values: &[&str]) -> bool {
    v.as_str().is_some_and(|x| values.contains(&x))
}
pub(super) fn config_marker(id: &str) -> String {
    digest(&json!([
        "vesivo",
        id,
        "feishu",
        "keychain",
        format!("appsecret:{id}")
    ]))
}
pub(super) fn proof(config: &V) -> Option<String> {
    let app = &config["apps"][0];
    let reference = &app["appSecret"];
    if !allowed_fields(
        config,
        &[
            "strictMode",
            "riskControl",
            "currentApp",
            "previousApp",
            "apps",
        ],
    ) || !allowed_fields(
        app,
        &[
            "name",
            "appId",
            "appSecret",
            "brand",
            "lang",
            "defaultAs",
            "strictMode",
            "dpopMode",
            "users",
        ],
    ) || app["brand"] != "feishu"
        || !app["users"].is_array()
        || items(&app["users"]).iter().any(|u| {
            !allowed_fields(u, &["userOpenId", "userName"])
                || !valid_id(&u["userOpenId"], "ou_")
                || !u["userName"].is_string()
        })
        || !allowed_fields(reference, &["source", "id"])
        || reference["source"] != "keychain"
        || reference["id"] != format!("appsecret:{}", s(&app["appId"]))
    {
        return None;
    }
    let strict = |v: &V| allowed(v, &["", "off", "bot", "user"]);
    if config.get("strictMode").is_some_and(|v| !strict(v))
        || config.get("riskControl").is_some_and(|v| !v.is_boolean())
        || config
            .get("previousApp")
            .is_some_and(|v| !allowed(v, &["", "vesivo"]))
        || app.get("lang").is_some_and(|v| !v.is_string())
        || app
            .get("defaultAs")
            .is_some_and(|v| !allowed(v, &["", "user", "bot", "auto"]))
        || app
            .get("strictMode")
            .is_some_and(|v| !v.is_null() && !strict(v))
        || app
            .get("dpopMode")
            .is_some_and(|v| !allowed(v, &["", "disabled", "preferred", "required"]))
    {
        return None;
    }
    Some(config_marker(s(&app["appId"])))
}
fn bounded(v: &V, max: usize) -> bool {
    !s(v).is_empty() && s(v).encode_utf16().count() <= max
}
fn secret(v: &V) -> bool {
    bounded(v, 4096) && !s(v).contains(['\r', '\n', '\0'])
}
fn has_controls(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_control())
}
fn awaiting(p: &V, now: i64) -> bool {
    if !allowed_fields(
        p,
        &["stage", "deviceCode", "url", "expiresAtMs", "intervalSec"],
    ) || p["stage"] != "awaiting_browser"
        || !bounded(&p["deviceCode"], 8192)
        || (cfg!(windows) && !uuid(&p["deviceCode"]))
        || has_controls(s(&p["deviceCode"]))
        || !bounded(&p["url"], 8192)
        || !(1..=now + 3_600_000).contains(&n(&p["expiresAtMs"]))
        || !(1..=60).contains(&n(&p["intervalSec"]))
    {
        return false;
    }
    let Some(u) = official_url(s(&p["url"])) else {
        return false;
    };
    if u.as_str() != s(&p["url"])
        || u.host_str() != Some("open.feishu.cn")
        || u.path() != "/page/cli"
    {
        return false;
    }
    let mut count = 0;
    for (key, value) in u.query_pairs() {
        match key.as_ref() {
            "user_code"
                if !value.is_empty()
                    && value.encode_utf16().count() <= 512
                    && !has_controls(&value) =>
            {
                count += 1
            }
            "lpv" | "ocv" | "from" => (),
            _ => return false,
        }
    }
    count == 1
}

impl Service {
    pub(super) fn saved_auth(&self) -> bool {
        self.connection
            .get("savedConfigurationAuthorization")
            .is_some()
    }
    pub(super) fn inspect_preparation(
        &mut self,
        publish: bool,
        identity: Option<&str>,
    ) -> Result<()> {
        let revision = self.revision()?;
        let c = self.read_profile().ok();
        self.running_connection()?;
        if self.revision()? != revision {
            return fail("conflict", "核对期间状态已变化，未恢复内部配置或发起授权。");
        }
        let marker = c.as_ref().and_then(|config| {
            let app = &config["appId"];
            config["proof"].as_str().filter(|hash| {
                self.connection
                    .get("savedConfigurationAuthorization")
                    .is_none_or(|v| v == *hash)
                    && identity.is_none_or(|id| app == id)
                    && (!self.replacing_app() || self.candidate_matches(app))
            })
        });
        let Some(marker) = marker else {
            self.connection["configState"] = json!("recovery_required");
            self.connection["oauthState"] = json!("needs_authorization");
            self.connection["reason"] = json!(
                "已有独立内部配置不完整、已变化或无法在本机核对。旧准备与安全材料保留；不会重新创建、重置配置或开始授权。"
            );
            self.changed()?;
            return fail("storage", s(&self.connection["reason"]));
        };
        if publish {
            let record = &mut self.connection;
            record["savedConfigurationAuthorization"] = json!(marker);
            record["configState"] = json!("ready");
            record["oauthState"] = json!("needs_authorization");
            record["identityState"] = json!("unverified");
            record["pendingIndependentConfirmation"] = json!(true);
            remove(record, "pendingBinding");
            record["reason"] = json!("已恢复本机配置，请授权飞书账号。");
            self.changed()?;
        }
        Ok(())
    }
    pub(super) fn matches_authorization_app(&self, app: &V) -> bool {
        self.connection["authorizationApp"]
            .as_str()
            .is_none_or(|expected| app == expected)
            && (!self.replacing_app() || self.candidate_matches(app))
    }
    pub(super) fn ensure_dpop_mode(&mut self, action: ProfilePolicy) -> Result<bool> {
        if let Some(issue) = self.apply_profile_policy(action)? {
            if action == ProfilePolicy::Exchange
                && self.connection["preferredGrant"] == "exchanging"
                && self.extension_pending()
            {
                // The original profile passed preflight, but the temporary
                // change failed before the device code was used. Recheck the
                // original login, including the app and policy, from scratch.
                self.fail_extension(Code::DpopMode, "failed")?;
            } else {
                self.login_failure(&json!({"kind":"auth","subtype":issue}))?;
            }
            return Ok(false);
        }
        Ok(true)
    }
    pub(super) fn rollback_exchange(&mut self) -> Result<Option<V>> {
        if self.connection["preferredGrant"] != "exchanging" || preferred_receipt(&self.connection)
        {
            return Ok(None);
        }
        if let Some(issue) = self.apply_profile_policy(ProfilePolicy::Rollback)? {
            return Ok(Some(json!({"kind":"auth","subtype":issue})));
        }
        remove(&mut self.connection, "preferredGrant");
        Ok(None)
    }
    fn apply_profile_policy(&mut self, action: ProfilePolicy) -> Result<Option<&'static str>> {
        let Ok(c) = self.read_profile() else {
            return Ok(Some("dpop_config"));
        };
        if !self.matches_authorization_app(&c["appId"])
            || (matches!(action, ProfilePolicy::Exchange | ProfilePolicy::Rollback)
                && self.connection["authorizationApp"] != c["appId"])
        {
            return Ok(Some("dpop_config"));
        }
        let current = dpop_mode(&self.connection);
        let policy = match action {
            // --no-wait never exchanges the code. Switch the checked original
            // app only for --device-code, recording the change before writing
            // the profile so an interrupted grant can restore its old policy.
            ProfilePolicy::Exchange if self.connection["preferredGrant"] == "requested" => {
                if current != "required" || c["dpopMode"] != current {
                    return Ok(Some("dpop_mode"));
                }
                self.connection["preferredGrant"] = json!("exchanging");
                self.changed()?;
                "preferred"
            }
            _ if c["dpopMode"] == current => return Ok(None),
            ProfilePolicy::Configure => current,
            ProfilePolicy::Rollback if current == "required" && c["dpopMode"] == "preferred" => {
                "required"
            }
            _ => return Ok(Some("dpop_mode")),
        };
        let command = if policy == "preferred" {
            "preferDpop"
        } else {
            "requireDpop"
        };
        let out = self.cli(command, &json!({}));
        self.running_connection()?;
        // An unconfirmed configuration write must not trigger another write
        // through the generic connection error handler.
        if out.is_ok_and(|v| v["ok"] == true)
            && self
                .read_profile()
                .is_ok_and(|v| v["dpopMode"] == policy && v["appId"] == c["appId"])
        {
            return Ok(None);
        }
        Ok(Some("dpop_mode"))
    }
    fn credential(&self, op: &str, v: Option<&V>) -> Result<V> {
        let attempt = &self.connection["attemptId"];
        if !uuid(attempt) || !self.independent_ready() {
            return Err(safe_error("validation"));
        }
        let mut p = json!({"operation":op,"attemptId":attempt});
        #[cfg(windows)]
        {
            p["slot"] = json!(self.cli_slot()?);
        }
        if let Some(value) = v {
            let bytes = value.to_string();
            if bytes.len() > 16384 {
                return Err(safe_error("storage"));
            }
            p["value"] = V::String(bytes);
        }
        let output = self.host.call("credential", p)?;
        if output.is_null() {
            return Ok(V::Null);
        }
        let V::String(raw) = output else {
            return Err(safe_error("storage"));
        };
        let raw = Zeroizing::new(raw);
        if raw.len() > 16384 {
            return Err(safe_error("storage"));
        }
        Ok(serde_json::from_str(&raw).unwrap_or(V::Bool(false)))
    }

    fn registration(&self, request: V) -> Result<V> {
        #[cfg(windows)]
        let request = {
            let mut p = request;
            p["attemptId"] = self.connection["attemptId"].clone();
            p["slot"] = json!(self.cli_slot()?);
            p
        };
        self.host.call("registration", request)
    }
    pub(super) fn finalize_config(&self, id: &str) -> Result<()> {
        if !uuid(&self.connection["attemptId"]) {
            return Ok(());
        }
        self.running_connection()?;
        let pending = self.credential("get", None)?;
        self.running_connection()?;
        if pending["stage"] == "created" && pending["appId"] == id {
            self.credential("delete", None)?;
        }
        Ok(())
    }
    pub(super) fn provision(&mut self, recovering: bool) -> Result<()> {
        self.running_connection()?;
        let mut p = self.credential("get", None)?;
        self.running_connection()?;
        if p.is_null() {
            if recovering {
                return Err(safe_error("unknown"));
            }
            self.credential(
                "set",
                Some(&json!({"stage":"begin_started","startedAtMs":self.now()})),
            )?;
            self.running_connection()?;
            let r = self.registration(json!({"action":"begin"}))?;
            #[cfg(windows)]
            {
                // The service persisted the browser metadata together with
                // its private device code before returning this reference.
                if !awaiting(&r, self.now()) {
                    return Err(safe_error("protocol"));
                }
                p = r;
            }
            #[cfg(not(windows))]
            {
                if !r["error"].is_null() {
                    return Err(safe_error(if r["error"] == "access_denied" {
                        "permission"
                    } else {
                        "auth"
                    }));
                }
                if !bounded(&r["device_code"], 8192)
                    || has_controls(s(&r["device_code"]))
                    || !bounded(&r["user_code"], 512)
                    || has_controls(s(&r["user_code"]))
                {
                    return Err(safe_error("protocol"));
                }
                let ttl = r["expire_in"]
                    .as_i64()
                    .or_else(|| r["expires_in"].as_i64())
                    .unwrap_or(600);
                if !(1..=3600).contains(&ttl) {
                    return Err(safe_error("protocol"));
                }
                let mut url = Url::parse("https://open.feishu.cn/page/cli").unwrap();
                url.query_pairs_mut()
                    .append_pair("user_code", s(&r["user_code"]))
                    .append_pair("lpv", "1.0.100")
                    .append_pair("ocv", "1.0.100")
                    .append_pair("from", "cli");
                let interval = r["interval"]
                    .as_i64()
                    .filter(|x| *x > 0)
                    .unwrap_or(5)
                    .min(60);
                p = json!({"stage":"awaiting_browser","deviceCode":r["device_code"],"url":url.as_str(),"expiresAtMs":self.now()+ttl*1000,"intervalSec":interval});
                self.credential("set", Some(&p))?;
            }
            self.running_connection()?;
        }
        match s(&p["stage"]) {
            "begin_started" => Err(safe_error("unknown")),
            "awaiting_browser" => {
                if !awaiting(&p, self.now()) {
                    return Err(safe_error("protocol"));
                }
                if n(&p["expiresAtMs"]) <= self.now() {
                    return self.login_failure(&denied("expired"));
                }
                self.ephemeral = json!({"url":p["url"],"expiresAtMs":p["expiresAtMs"]});
                self.connection["oauthState"] = json!("waiting_browser");
                self.changed()?;
                self.schedule_connection(self.now(), Action::Poll(p));
                Ok(())
            }
            "created" => self.save_registration(&p),
            _ => Err(safe_error("storage")),
        }
    }
    pub(super) fn poll_registration(&mut self, mut pending: V) -> Result<()> {
        self.running_connection()?;
        if self.now() >= n(&pending["expiresAtMs"]) {
            return self.login_failure(&denied("expired"));
        }
        let response =
            self.registration(json!({"action":"poll","device_code":pending["deviceCode"]}));
        let interval = n(&pending["intervalSec"]);
        match response {
            Err(e) if e.kind == "network" => pending["intervalSec"] = json!((interval + 1).min(60)),
            Err(e) => return Err(e),
            Ok(r) => {
                let brand = &r["user_info"]["tenant_brand"];
                if !brand.is_null() && brand != "" && brand != "feishu" {
                    return Err(safe_error("unsupported"));
                }
                match s(&r["error"]) {
                    "authorization_pending" => (),
                    "slow_down" => {
                        pending["intervalSec"] = json!((interval + 5).min(60));
                        self.credential("set", Some(&pending))?;
                    }
                    "access_denied" => {
                        return self.login_failure(
                            &json!({"kind":"permission","reason":"owner_declined"}),
                        );
                    }
                    "expired_token" | "invalid_grant" => {
                        return self.login_failure(&denied("expired"));
                    }
                    "" if r["error"].is_null() || r["error"] == "" => {
                        #[cfg(windows)]
                        let issued = r["storedByService"] == true
                            && allowed_fields(&r, &["client_id", "storedByService"]);
                        #[cfg(not(windows))]
                        let issued = !r["client_secret"].is_null();
                        if !r["client_id"].is_null() && issued {
                            if !app_id(&r["client_id"])
                                || (!cfg!(windows) && !secret(&r["client_secret"]))
                            {
                                return Err(safe_error("protocol"));
                            }
                            if self.replacing_app()
                                && r["client_id"]
                                    == self.connection["previousConnection"]["authorizationApp"]
                            {
                                self.running_connection()?;
                                return self.return_to_original(SelectionEnd::SameApp);
                            }
                            #[cfg(windows)]
                            let created = json!({"stage":"created","appId":r["client_id"],"storedByService":true});
                            #[cfg(not(windows))]
                            let created = json!({"stage":"created","appId":r["client_id"],"appSecret":r["client_secret"],"createdAtMs":self.now()});
                            // Preserve the result even when the user cancelled while this
                            // response was in flight. A cancelled operation must not invoke CLI.
                            #[cfg(not(windows))]
                            self.credential("set", Some(&created))?;
                            self.running_connection()?;
                            return self.save_registration(&created);
                        }
                        #[cfg(windows)]
                        return Err(safe_error("protocol"));
                    }
                    _ => return Err(safe_error("auth")),
                }
            }
        }
        self.running_connection()?;
        let due = (self.now() + n(&pending["intervalSec"]) * 1000).min(n(&pending["expiresAtMs"]));
        self.schedule_connection(due, Action::Poll(pending));
        Ok(())
    }
    fn save_registration(&mut self, pending: &V) -> Result<()> {
        #[cfg(windows)]
        let valid = pending["storedByService"] == true
            && allowed_fields(
                pending,
                &["stage", "appId", "storedByService", "createdAtMs"],
            );
        #[cfg(not(windows))]
        let valid = secret(&pending["appSecret"]);
        if !app_id(&pending["appId"]) || !valid {
            return Err(safe_error("protocol"));
        }
        self.running_connection()?;
        self.ephemeral = V::Null;
        if self.replacing_app() {
            if pending["appId"] == self.connection["previousConnection"]["authorizationApp"] {
                return self.return_to_original(SelectionEnd::SameApp);
            }
            if self.connection["authorizationApp"].is_string()
                && self.connection["authorizationApp"] != pending["appId"]
            {
                return Err(safe_error("storage"));
            }
            self.connection["authorizationApp"] = pending["appId"].clone();
        }
        self.connection["configState"] = json!("remote_created_local_pending");
        self.connection["oauthState"] = json!("polling");
        self.changed()?;
        if self.has_config()? {
            return Err(safe_error("storage"));
        }
        #[cfg(windows)]
        let init = json!({"appId":pending["appId"],"attemptId":self.connection["attemptId"]});
        #[cfg(not(windows))]
        let init = json!({"appId":pending["appId"],"appSecret":pending["appSecret"]});
        let saved = self.cli("configInit", &init)?;
        self.running_connection()?;
        if saved["ok"] != true
            || !self
                .read_profile()
                .is_ok_and(|v| v["appId"] == pending["appId"])
        {
            self.connection["configState"] = json!("recovery_required");
            self.connection["oauthState"] = json!("needs_authorization");
            self.connection["reason"] =
                json!("连接准备结果待恢复。不会重复创建或重置配置；请先恢复已有结果。");
            self.auth_end(Code::Storage, None);
            return self.changed();
        }
        self.credential("delete", None)?;
        self.running_connection()?;
        self.connection["configState"] = json!("ready");
        self.changed()?;
        self.begin_authorization(None)
    }

    fn assert_archivable(&self, id: &str) -> Result<()> {
        if self.sleeping || self.cancelled() {
            return fail("process", "当前本机活动尚不能归档连接准备。");
        }
        if !self.independent_ready() || self.connection["sharedStorageAccepted"] != false {
            return fail("permission", "仅可归档本人已接受的 Vesivo 独立连接准备。");
        }
        if self.connection["attemptId"] != id {
            return fail("conflict", "当前连接准备已变化，请刷新后核对。");
        }
        if self.saved_auth() {
            return fail(
                "permission",
                "本次准备已保存过内部配置，不能归档或重新创建。当前配置与旧恢复材料均保留待核对。",
            );
        }
        let c = &self.connection;
        if c["creationStarted"] != true
            || c["configState"] != "recovery_required"
            || c["identityState"] != "unverified"
            || !matches!(
                s(&c["oauthState"]),
                "cancelled"
                    | "expired"
                    | "declined_by_owner"
                    | "needs_authorization"
                    | "network_error"
                    | "organization_blocked"
                    | "capability_limited"
                    | "security_confirmation_required"
            )
        {
            return fail(
                "permission",
                "仅可归档已经停止、尚未保存配置的连接准备。已有结果应先恢复。",
            );
        }
        if self.has_config()? {
            return fail(
                "permission",
                "当前独立配置已经存在，请恢复已有连接，不归档准备。",
            );
        }
        Ok(())
    }
    pub(super) fn archive_preparation(&mut self, p: &V) -> Result<()> {
        if p["confirm"] != true || !uuid(&p["attemptId"]) {
            return Err(safe_error("validation"));
        }
        let id = s(&p["attemptId"]);
        self.assert_archivable(id)?;
        // The single-writer queue has already joined outstanding CLI/model
        // calls. Do not release the attempt while any deferred work is live.
        if self.connection_busy() {
            return fail("storage", "当前连接活动尚未收敛，未归档准备。");
        }
        self.maintenance = true;
        let result = (|| {
            self.stop();
            self.paused = true;
            self.set("paused", &json!(true))?;
            self.aset("enabled", &json!(false))?;
            self.changed()?;
            let revision = self.revision()?;
            let session = self.connection["sessionId"].clone();
            self.assert_archivable(id)?;
            let pending = self.credential("get", None).map_err(|_| {
                Error::new(
                    "storage",
                    "本次准备尚未安全收敛或恢复项无法核对，未归档。旧恢复材料已保留，请稍后核对。",
                )
            })?;
            if self.cancelled()
                || self.revision()? != revision
                || self.connection["sessionId"] != session
            {
                return fail("conflict", "归档期间状态已变化，旧准备未解除。");
            }
            self.assert_archivable(id)?;
            let key = if pending["appId"].is_null() {
                &pending["client_id"]
            } else {
                &pending["appId"]
            };
            let value = if pending["appSecret"].is_null() {
                &pending["client_secret"]
            } else {
                &pending["appSecret"]
            };
            if app_id(key)
                && (secret(value) || (cfg!(windows) && pending["storedByService"] == true))
            {
                return fail(
                    "permission",
                    "本次准备已取得应用凭据，请恢复同一准备；不会归档或重新创建。",
                );
            }
            if !awaiting(&pending, self.now()) {
                return fail(
                    "unknown",
                    "本次准备的恢复项不完整或结果无法确认，未归档。请保留原记录并核对；不会重新发起。",
                );
            }
            let mut archives = self.get("preparationArchives", json!([]))?;
            if !archives.is_array()
                || items(&archives)
                    .iter()
                    .any(|x| !x["attemptId"].is_string() || x["attemptId"] == id)
            {
                return fail("storage", "原准备归档记录无法确认，当前恢复项已保留。");
            }
            archives.as_array_mut().unwrap().push(json!({"attemptId":id,"sessionId":session,"profile":PROFILE,"configState":self.connection["configState"],"oauthState":self.connection["oauthState"],"recoveryStage":"awaiting_browser","archivedAtMs":self.now(),"remoteOutcome":"unknown"}));
            let mut next = merged(
                self.connection.clone(),
                &json!({"configState":"missing","oauthState":"disconnected","identityState":"unverified","sessionId":null,"attemptId":null,"canOpenBrowser":false,"pendingIndependentConfirmation":true,"reason":"本次准备已在本机归档，旧恢复材料保留，飞书远端结果未确认。尚未开始新的准备；再次开始需要本人单独决定。"}),
            );
            remove(&mut next, "creationStarted");
            remove(&mut next, "pendingBinding");
            self.atomic(|| {
                self.assert_archivable(id)?;
                self.set("preparationArchives", &archives)?;
                self.set("connection", &next)?;
                self.bump()
            })?;
            self.connection = next;
            self.forget_diagnostic_context();
            self.ephemeral = V::Null;
            self.host
                .emit(json!({"event":"state","snapshot":self.snapshot()?}));
            Ok(())
        })();
        self.maintenance = false;
        result
    }
}
