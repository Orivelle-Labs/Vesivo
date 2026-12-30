//! An extra grant runs against the existing CLI profile. Suspend account
//! operations during the exchange and keep an owner guard across restarts.
//! Only a checked local login can resume them, never a saved UI snapshot.
use super::*;

impl Service {
    pub(super) fn start_extension(&mut self, p: &V) -> Result<()> {
        self.require_identity()?;
        let requested = &p["capabilities"];
        let granted = &self.connection["scopeGranted"];
        let scopes = tool_scopes(granted, requested);
        if p["confirm"] != true || scopes.is_err() {
            return fail("validation", "请选择明确的工具能力并确认申请范围。");
        }
        let available = granted_capabilities(granted);
        if items(requested).iter().all(|k| available.contains(&s(k))) {
            return fail("conflict", "所选权限已获授权，无需重复申请。");
        }
        if self.connection_busy() {
            return fail("conflict", "当前连接确认仍在进行。");
        }
        let bound = self.binding()?;
        let owner = binding_key(&bound)?;
        self.connection["authorizationApp"] = bound["appId"].clone();
        self.connection["extension"] = json!({"owner":owner,"requested":requested});
        select_login_policy(&mut self.connection, false);
        self.start_session()?;
        self.auth_begin(Operation::Extend);
        self.schedule_connection(
            self.now(),
            Action::Begin {
                extension: Some(scopes?),
            },
        );
        Ok(())
    }

    pub(super) fn extension_pending(&self) -> bool {
        let c = &self.connection;
        c["extension"].is_object()
            && c["extension"]["recovery"].is_null()
            && c["refresh"]["status"] == "local_metadata"
    }

    // A suspended poll and a suspended check can both be resumed by
    // looking up the local login. Never replay the device code.
    pub(super) fn interrupted_extension(&self) -> bool {
        let c = &self.connection;
        c["oauthState"] == "cancelled"
            && c["extension"].is_object()
            && c["extension"]["recovery"] != "blocked"
            && c["identityState"] == "unverified"
            && c["refresh"]["status"] == "local_metadata"
            && !self.connection_busy()
            && verified_feishu_protection(c)
            && self.original_binding().is_ok()
    }

    // The 1.2.14 exchange failure has no extension marker. Offer an explicit
    // check only for an existing protected account on the original app.
    pub(super) fn can_restore_original(&self) -> bool {
        let c = &self.connection;
        matches!(self.bearer_recovery(), Some("single" | "same"))
            && pinned(c)
            && verified_feishu_protection(c)
            && c["refresh"]["status"] == "local_metadata"
            && self.original_binding().is_ok()
    }

    pub(super) fn original_binding(&self) -> Result<V> {
        let c = &self.connection;
        let bound = self.binding()?;
        let owner = binding_key(&bound)?;
        if !self.independent_ready()
            || self.replacing_app()
            || c["assetState"] != "verified"
            || c["configState"] != "ready"
            || !c["pendingBinding"].is_null()
            || yes(&c["pendingIndependentConfirmation"])
            || self.saved_auth()
            || bound["configInstance"] != self.config_instance
            || bound["appId"] != c["authorizationApp"]
            || c["accountAlias"] != format!("account-{}", &owner[..12])
            || (c.get("extension").is_some() && c["extension"]["owner"] != owner)
        {
            return Err(safe_error("auth"));
        }
        Ok(bound)
    }

    pub(super) fn fail_extension(&mut self, code: Code, cause: &str) -> Result<()> {
        // Preserve the reason for the failed grant separately from the result
        // of checking the previously verified owner's login.
        self.auth_end(code, self.connection["extension"]["owner"].as_str());
        self.check_original(cause, true)
    }

    pub(super) fn check_original(&mut self, cause: &str, background: bool) -> Result<()> {
        let bound = self.original_binding()?;
        if !verified_feishu_protection(&self.connection) {
            return Err(safe_error("auth"));
        }
        let owner = binding_key(&bound)?;
        if !self.connection["extension"]["recovery"].is_string() {
            self.connection["extension"] = json!({"owner":owner,"recovery":cause});
        }
        self.restore_extension(background)
    }

    pub(super) fn restore_extension(&mut self, background: bool) -> Result<()> {
        // start_session stops and drops any outstanding login process first.
        self.start_session()?;
        self.auth_begin(Operation::Restore);
        self.schedule_connection(self.now(), Action::Restore);
        if !background {
            // Respond synchronously to a manual restore. Use the same failure
            // handling as startup so a transport error cannot strand polling.
            self.connection_tick()?;
        }
        Ok(())
    }

    pub(super) fn finish_extension(&mut self) {
        let c = &self.connection;
        let extension = &c["extension"];
        let granted = granted_capabilities(&c["scopeGranted"]);
        self.feishu.extension_notice = match s(&extension["recovery"]) {
            "bearer" => Some("飞书返回的新凭据未绑定本机，扩展权限未生效。已核验并恢复原连接。"),
            "cancelled" => Some("已取消扩展权限申请，已核验并恢复原连接。"),
            "declined" => Some("本次扩展权限申请未获批准，已核验并恢复原连接。"),
            "expired" => Some("扩展权限申请已过期，已核验并恢复原连接。"),
            "legacy" => Some("已核验并恢复原连接。请查看当前已授权的权限。"),
            "" if items(&extension["requested"])
                .iter()
                .all(|key| granted.contains(&s(key))) =>
            {
                None
            }
            "" => Some("飞书未授予全部所选权限。请查看当前已授权的权限。"),
            _ => Some("扩展权限申请未完成，已核验并恢复原连接。"),
        };
        remove(&mut self.connection, "extension");
    }
}
