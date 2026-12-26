//! A proposed app has its own CLI home and an unverified connection. The old
//! binding stays active in storage (but cannot be used) until confirmation.
//! Persist the selection and its rollback target together, never move a CLI
//! directory or copy credentials across profiles.
use super::*;
use connection::{binding, initial, refresh_metadata, tool_permissions};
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
        self.read_profile().is_ok_and(|c| {
            c["dpopMode"] == dpop_mode(&self.connection) && self.candidate_matches(&c["appId"])
        })
    }
    fn original_matches(&self, c: &V) -> Result<bool> {
        let config = self.profile_action(ProfileAction::ReadConfig, slot(c)?)?;
        let b = self.binding()?;
        Ok(config["appId"] == c["authorizationApp"]
            && config["dpopMode"] == dpop_mode(c)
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
        self.profile_action(ProfileAction::CreateSlot, Some(id))?;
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
            self.running_connection()?;
            pending_instance(&next, &json!(self.config_instance))?;
            self.atomic(|| {
                self.set("connection", &next)?;
                self.bump()
            })
        })();
        if let Err(e) = result {
            let _ = self.profile_action(ProfileAction::DiscardSlot, Some(id));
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
        #[cfg(windows)]
        let request = json!({"operation":"delete","attemptId":attempt,"slot":id});
        #[cfg(not(windows))]
        let request = json!({"operation":"delete","attemptId":attempt});
        let removed = self.host.call("credential", request);
        let discarded = self.profile_action(ProfileAction::DiscardSlot, Some(id));
        // On Windows the service also owns credentials outside the directory.
        // A failed cleanup cannot be reported as a successful cancellation.
        if cfg!(windows) && (removed.is_err() || discarded.is_err()) {
            let message =
                "已返回原应用，但候选应用的本机清理未完成。请检查独立飞书服务和本机存储权限。";
            self.connection["reason"] = json!(message);
            self.changed()?;
            return fail("storage", message);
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
        // Make the slot non-disposable before publishing it. A failed SQLite
        // transaction can retry this idempotent operation after a restart.
        #[cfg(windows)]
        {
            if self.host.call(
                "profile",
                json!({"operation":"commitSlot","slot":self.cli_slot()?}),
            )? != true
            {
                return Err(safe_error("storage"));
            }
            self.running_connection()?;
        }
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
