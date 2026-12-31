use super::*;
use preparation::ProfilePolicy;
pub(super) fn initial(profile: &str) -> V {
    json!({"profile":PROFILE,"profileInstance":profile,"independentStorageAccepted":false,"pendingIndependentConfirmation":true,"assetState":"verified","configState":"missing","oauthState":"disconnected","identityState":"unverified","sessionId":null,"attemptId":null,"displayName":null,"accountAlias":null,"scopeGranted":[],"scopeMissing":[],"refresh":{"issued":false,"expiresAt":null,"status":"not_verified"},"readReady":false,"sendAvailable":false,"reason":null,"canOpenBrowser":false,"sharedStorageAccepted":false})
}
fn problem(r: &V) -> (&'static str, String) {
    let subtype = s(&r["subtype"]);
    let k = r["kind"].as_str().unwrap_or("auth");
    if r["reason"] == "owner_declined" {
        return (
            "declined_by_owner",
            "本人未批准本次连接，不会自动重新发起。".into(),
        );
    }
    if subtype.starts_with("dpop_") {
        // The CLI's message, hints, paths, and unrecognized subtypes are
        // deliberately excluded from both SQLite and the public status.
        let reason = match subtype {
            "dpop_clock_sync_failed" => {
                "DPoP 签名时间未能与飞书同步。请核对本机的日期与时间和网络后再检查连接。"
            }
            "dpop_key_unavailable" | "dpop_key_missing" => {
                "无法读取或保存当前飞书登录绑定的 DPoP 密钥。请解锁这台电脑后重新核对连接。若仍失败，请重新授权。"
            }
            "dpop_binding_mismatch" => {
                "飞书登录与本机 DPoP 密钥不匹配。请确认使用原账号，并重新授权。"
            }
            "dpop_token_rejected" => {
                "飞书在签发或续期时拒绝了 DPoP 签名。请核对系统时间和网络，仍然失败时请重新授权。"
            }
            "dpop_proof_failed" => "本次请求未能生成 DPoP 签名。请在本机重新核对连接。",
            "dpop_unbound" => "本机保存的登录未绑定 DPoP 密钥。请用原飞书账号重新授权。",
            "dpop_issuance" if r["reason"] == "bearer_issued" => {
                "飞书本次只返回了普通登录凭据（Bearer），缺少设备绑定（DPoP）。"
            }
            "dpop_issuance" => {
                "本次授权未取得绑定本机的登录凭据（DPoP）。已保留应用配置，请联系飞书支持核对凭据签发情况。"
            }
            "dpop_readback" => {
                "飞书已完成授权，但本机登录与本次凭据或保护要求不一致。请确认使用的是同一账号。"
            }
            "dpop_required" => {
                "飞书未能确认本次登录的 DPoP 保护。已停止连接，请核对账号后重新授权。"
            }
            "dpop_config" => {
                "无法安全读取 Vesivo 的独立飞书配置。请检查本机存储权限后再核对 DPoP 保护。"
            }
            "dpop_mode" => "独立飞书配置与本次登录保护策略不一致。请在本机核对连接配置。",
            "dpop_provider" => {
                "当前 DPoP 密钥的存储方式或保护级别与 Vesivo 要求不符，请核对当前独立连接。"
            }
            "dpop_metadata" => "飞书未返回完整的 DPoP 保护状态。请重新核对连接。",
            _ => "飞书的 DPoP 请求保护检查未通过。请在本机核对连接。",
        };
        return ("needs_authorization", reason.to_owned());
    }
    if subtype == "challenge_required" {
        return ("security_confirmation_required","飞书要求本人完成安全确认。请在官方客户端或授权页面完成后恢复连接；已有配置和数据仍保留。".into());
    }
    let state = match k {
        "network" => "network_error",
        "expired" => "expired",
        "permission" => "capability_limited",
        _ => "needs_authorization",
    };
    let reason = if matches!(
        subtype,
        "missing_scope" | "token_scope_insufficient" | "app_scope_not_applied"
    ) {
        "此项访问能力尚未获准，请核对平台授权范围；已获准能力和本机数据仍保留。".to_owned()
    } else if subtype == "token_expired" || k == "expired" {
        "本人登录或本次授权已失效，请重新授权。已保存数据和原范围仍保留。".to_owned()
    } else if k == "permission" {
        "当前访问能力受限，请核对平台授权或安全要求；已有配置和数据仍保留。".to_owned()
    } else {
        safe_error(k).message
    };
    (state, reason)
}
pub(super) fn binding(data: &V, instance: &str) -> V {
    json!({"platform":"feishu","tenantId":data["tenantId"],"appId":data["appId"],"userOpenId":data["userOpenId"],"configInstance":instance})
}
pub(super) fn sync_read_permissions(c: &mut V) {
    c["scopeMissing"] = json!(
        READ_SCOPES
            .iter()
            .filter(|scope| !contains(&c["scopeGranted"], scope))
            .collect::<Vec<_>>()
    );
    c["oauthState"] = json!(if items(&c["scopeMissing"]).is_empty() {
        "complete"
    } else {
        "partial"
    });
}
// A scope explicitly rejected by the endpoint can still appear in the
// CLI's cached login metadata. Only a new grant clears that mismatch.
fn effective_scopes(c: &V, account: &str, scopes: &V) -> V {
    let mut granted = scopes.clone();
    if c["reactionDeniedFor"] == account
        && let Some(list) = granted.as_array_mut()
    {
        list.retain(|s| s != REACTION_READ);
    }
    if c["searchDeniedFor"] == account
        && let Some(list) = granted.as_array_mut()
    {
        list.retain(|s| s != MESSAGE_SEARCH);
    }
    granted
}
pub(super) fn refresh_metadata(data: &V) -> V {
    json!({"issued":yes(&data["refreshTokenPresent"]),"expiresAt":data["refreshExpiresAt"],"status":"local_metadata",
        "accessExpiresAt":data["accessExpiresAt"],"tokenType":data["tokenType"],"dpopKeyStatus":data["dpopKeyStatus"],
        "dpopKeyProvider":data["dpopKeyProvider"],"dpopKeySecurityLevel":data["dpopKeySecurityLevel"]})
}

impl Service {
    pub(crate) fn connection_init(&mut self) -> Result<()> {
        if self.connection.is_null() {
            self.connection = initial(&self.profile_instance);
        }
        if !self.connection.is_object() {
            return Err(safe_error("storage"));
        }
        if self.connection.get("profile").is_none() {
            self.set("legacySharedConnection", &self.connection)?;
            self.set("legacySharedConfigInstance", &json!(self.config_instance))?;
            self.migrating_profile = true;
            self.set("paused", &json!(true))?;
            self.connection = initial(&self.profile_instance);
            self.connection["profile"] = json!("reconnect-required");
            self.connection["reason"] = json!(
                "原共享连接仅作为历史保留。请为 Vesivo 重新本人连接；不会读取或迁入旧配置、凭据，也不会重试旧准备。"
            );
        } else if !matches!(
            s(&self.connection["profile"]),
            PROFILE | "reconnect-required"
        ) {
            return fail("unsupported", "该连接来自不支持的独立运行版本。");
        }
        let c = &mut self.connection;
        c["profileInstance"] = json!(self.profile_instance);
        c["sharedStorageAccepted"] = json!(false);
        c["canOpenBrowser"] = json!(false);
        // An older release may have saved a complete grant before reaction
        // access became part of sign-in. Never turn a failed login into one.
        if c["configState"] == "ready"
            && matches!(s(&c["oauthState"]), "ready" | "complete" | "partial")
        {
            sync_read_permissions(c);
        }
        if matches!(s(&c["oauthState"]), "waiting_browser" | "polling") {
            c["oauthState"] = json!(if c["extension"].is_object() {
                "cancelled"
            } else {
                "needs_authorization"
            });
            c["reason"] = json!("上次确认已中断。请先恢复已有登录，核对结果后再决定是否重新授权。");
        }
        if c["configState"] == "preparing" {
            c["configState"] = json!("recovery_required");
            c["reason"] = json!("上次连接准备结果未知，请先恢复现有结果，不能重复创建。");
        }
        if matches!(s(&c["identityState"]), "verified" | "restoring") {
            c["identityState"] = json!("unverified");
            c["reason"] = json!("已有连接记录，恢复后核对本人身份。");
        }
        if c["configState"] == "ready" && c["identityState"] == "unverified" {
            // 1.2.6 stored an exact, locally generated message for this
            // specific result even when diagnostic retention was disabled.
            if c["oauthState"] == "needs_authorization"
                && c["dpopFailure"] == "issuance"
                && app_id(&c["authorizationApp"])
                && c["reason"]
                    == "飞书本次只返回了普通登录凭据（Bearer），缺少设备绑定（DPoP）。已保留配置，请联系飞书支持核对本次签发。"
            {
                c["bearerIssued"] = json!(true);
                c["reason"] =
                    json!(problem(&json!({"subtype":"dpop_issuance","reason":"bearer_issued"})).1);
            }
            if matches!(
                s(&c["oauthState"]),
                "complete" | "partial" | "network_error"
            ) && bearer(&c["refresh"])
                && !verified_feishu_protection(c)
            {
                c["oauthState"] = json!("needs_authorization");
                c["dpopFailure"] = json!("saved");
                c["reason"] = json!(problem(&json!({"subtype":"dpop_unbound"})).1);
            } else if c["oauthState"] == "needs_authorization"
                && c["reason"] == "当前飞书登录未绑定 DPoP 密钥。请重新授权以启用请求保护。"
            {
                // Older versions did not record which step failed.
                c["dpopFailure"] = json!("unknown");
                c["reason"] = json!(problem(&json!({"subtype":"dpop_required"})).1);
            }
        }
        self.validate_app_selection()
    }
    pub(super) fn dpop_failure(&self) -> Option<&str> {
        let c = &self.connection;
        let stage = s(&c["dpopFailure"]);
        (c["configState"] == "ready"
            && c["oauthState"] == "needs_authorization"
            && c["identityState"] == "unverified"
            && matches!(stage, "saved" | "issuance" | "readback" | "unknown"))
        .then_some(stage)
    }
    pub(crate) fn connection_view(&self, send_available: bool) -> V {
        // Keep extensions in the record, never expose private attempts, tokens
        // or unrecognized fields to the UI.
        let mut c = json!({});
        for k in [
            "profile",
            "independentStorageAccepted",
            "assetState",
            "configState",
            "oauthState",
            "identityState",
            "sessionId",
            "attemptId",
            "displayName",
            "accountAlias",
            "scopeGranted",
            "scopeMissing",
            "reason",
            "sharedStorageAccepted",
        ] {
            c[k] = self.connection[k].clone();
        }
        let mut r = json!({});
        for k in [
            "issued",
            "expiresAt",
            "status",
            "accessExpiresAt",
            "tokenType",
            "dpopKeyStatus",
            "dpopKeyProvider",
            "dpopKeySecurityLevel",
        ] {
            if let Some(x) = self.connection["refresh"].get(k) {
                r[k] = x.clone();
            }
        }
        c["refresh"] = r;
        if self.connection.get("dpopMode").is_some() || pinned(&self.connection) {
            c["dpopMode"] = json!(dpop_mode(&self.connection));
        }
        if pinned(&self.connection) {
            c["dpopPinned"] = json!(true);
        }
        if let Some(id) = self.current_diagnostic_id() {
            c["diagnosticId"] = json!(id);
        }
        if let Some(stage) = self.dpop_failure() {
            c["dpopFailure"] = json!(stage);
        }
        if let Some(state) = self.bearer_recovery() {
            c["bearerRecovery"] = json!(state);
            if self.can_restore_original() {
                c["canRestoreOriginal"] = json!(true);
            }
        }
        if self.verified_connection() {
            c["grantedCapabilities"] = json!(granted_capabilities(&c["scopeGranted"]));
            if let Some(notice) = self.feishu.extension_notice {
                c["extensionNotice"] = json!(notice);
            }
        }
        if self.replacing_app() {
            c["replacingApp"] = json!(true);
        }
        if self.connection["canRecheckDpop"] == true
            && c["oauthState"] == "needs_authorization"
            && c["configState"] == "ready"
            && c["identityState"] == "unverified"
            && c["accountAlias"].is_string()
        {
            c["canRecheckDpop"] = json!(true);
        }
        c["canOpenBrowser"] = json!(self.can_open());
        c["sendAvailable"] = json!(send_available);
        if c["configState"] == "ready"
            && c["oauthState"] == "needs_authorization"
            && c["reason"] == safe_error("auth").message
        {
            c["reason"] = json!("未找到有效登录，请授权飞书账号。");
        }
        let granted = &c["scopeGranted"];
        c["readReady"] = json!(
            self.verified_connection()
                && contains(granted, CHAT_READ)
                && contains(granted, MESSAGE_READ)
                && (contains(granted, DIRECT_READ) || contains(granted, GROUP_READ))
        );
        c
    }
    fn can_open(&self) -> bool {
        n(&self.ephemeral["expiresAtMs"]) > self.now()
            && official_url(s(&self.ephemeral["url"])).is_some()
    }
    pub(crate) fn interrupt_connection(&mut self) {
        self.auth_end(Code::Cancelled, None);
        self.feishu.job = None;
        self.ephemeral = V::Null;
        let c = &mut self.connection;
        if c["identityState"] == "restoring" {
            c["identityState"] = json!("unverified");
        }
        if matches!(
            s(&c["configState"]),
            "preparing" | "remote_created_local_pending"
        ) {
            c["configState"] = json!("recovery_required");
        }
        if matches!(s(&c["oauthState"]), "waiting_browser" | "polling") {
            c["oauthState"] = json!("cancelled");
        }
    }
    pub(crate) fn connection_busy(&self) -> bool {
        self.feishu.job.is_some() || !self.ephemeral.is_null()
    }
    pub(crate) fn restoring_connection(&self) -> bool {
        self.ephemeral.is_null()
            && self
                .feishu
                .job
                .as_ref()
                .is_some_and(|job| matches!(job.action, Action::Restore))
    }
    pub(super) fn schedule_connection(&mut self, due: i64, action: Action) {
        self.feishu.job = Some(Job {
            epoch: self.epoch,
            session: s(&self.connection["sessionId"]).to_owned(),
            due,
            action,
        });
    }
    pub(super) fn start_session(&mut self) -> Result<()> {
        self.stop();
        self.feishu.extension_notice = None;
        remove(&mut self.connection, "canRecheckDpop");
        remove(&mut self.connection, "dpopFailure");
        remove(&mut self.connection, "bearerIssued");
        remove(&mut self.connection, "replacementResult");
        self.connection["sessionId"] = json!(self.id());
        let checking_original =
            self.connection["extension"].is_object() && !self.extension_pending();
        self.connection["identityState"] = json!(if checking_original {
            "restoring"
        } else {
            "unverified"
        });
        self.connection["oauthState"] = json!("polling");
        self.changed()
    }
    fn restore_startup(&mut self) -> Result<()> {
        if self.startup_handled {
            return Ok(());
        }
        // Diagnostic records and recognition windows include fresh IDs and
        // timestamps. Wait for the supervisor to verify the trial copy.
        self.atomic(|| {
            self.finish_focus_recovery()?;
            self.migrate_task_extraction()
        })?;
        self.startup_handled = true;
        let c = &self.connection;
        if !self.sleeping && self.interrupted_extension() {
            return self.check_original("interrupted", true);
        }
        if self.connection_busy()
            || self.replacing_app()
            || self.sleeping
            || !self.independent_ready()
            || c["assetState"] != "verified"
            || c["configState"] != "ready"
            || c["identityState"] != "unverified"
            || !matches!(
                s(&c["oauthState"]),
                "complete" | "partial" | "network_error"
            )
            || self.active_key()?.is_empty()
            || self.binding()?.is_null()
            || !c["pendingBinding"].is_null()
            || yes(&c["pendingIndependentConfirmation"])
            || c.get("savedConfigurationAuthorization").is_some()
            || !verified_feishu_protection(c)
        {
            return Ok(());
        }
        if !self.has_config()? {
            self.connection["oauthState"] = json!("needs_authorization");
            self.connection["reason"] = json!("本机飞书配置缺失，请重新连接。");
            return self.changed();
        }
        self.connection["sessionId"] = json!(self.id());
        self.auth_begin(Operation::Restore);
        self.connection["identityState"] = json!("restoring");
        self.connection["reason"] = V::Null;
        self.changed()?;
        self.schedule_connection(self.now(), Action::Restore);
        Ok(())
    }
    fn start_connection(&mut self, mode: &str, strict: bool) -> Result<()> {
        if !matches!(mode, "create" | "restore" | "reauthorize" | "replaceApp") {
            return fail("validation", "请选择新连接或恢复。");
        }
        self.require_owned()?;
        if !self.independent_ready() {
            return fail("permission", "请先阅读并同意 Vesivo 独立存储说明。");
        }
        if self.feishu.job.is_some() {
            return fail("conflict", "当前连接仍在进行。");
        }
        if mode == "restore" {
            if self.can_restore_original() {
                return self.check_original("legacy", false);
            }
            if self.connection["extension"].is_object() {
                if self.extension_pending() {
                    return self.check_original("interrupted", false);
                }
                self.original_binding()?;
                return self.restore_extension(false);
            }
        }
        if mode == "replaceApp" {
            return self.start_replacement(strict);
        }
        if self.replacing_app()
            && (self.connection_busy()
                || self.connection["identityState"] == "awaiting_confirmation"
                || mode == "reauthorize")
        {
            return fail("conflict", "请先完成本次应用选择或返回原应用。");
        }
        let recovery = matches!(
            s(&self.connection["configState"]),
            "preparing" | "remote_created_local_pending" | "recovery_required"
        );
        let saved = self.saved_auth();
        if (saved || recovery)
            && (self.connection["creationStarted"] != true || !uuid(&self.connection["attemptId"]))
        {
            return fail(
                "unknown",
                "当前准备记录无法确认，已有配置与恢复材料保留，不开始新的准备或授权。",
            );
        }
        if mode == "create" && recovery && !saved {
            return fail(
                "permission",
                "本次准备尚未恢复，请先核对已有结果，不重新创建或重置配置。",
            );
        }
        let config = self.has_config()?;
        if self.replacing_app() && mode == "create" && !config {
            return fail("conflict", "请先恢复本次选择或返回原应用。");
        }
        if mode == "reauthorize" {
            if self.dpop_failure().is_none() || !config || self.connection_busy() {
                return fail("conflict", "原连接状态已变化，未重新授权或创建应用。");
            }
            let app = self.configured_app()?;
            let bound = self.binding()?;
            if !bound.is_null() && bound["appId"] != app
                || self.connection["authorizationApp"]
                    .as_str()
                    .is_some_and(|previous| previous != app)
            {
                return fail("conflict", "飞书应用配置已更换，请核对原连接。");
            }
            self.connection["authorizationApp"] = json!(app);
        }
        if mode != "restore" {
            remove(&mut self.connection, "extension");
            select_login_policy(&mut self.connection, strict);
        }
        self.start_session()?;
        self.auth_begin(if mode == "restore" {
            Operation::Restore
        } else {
            Operation::Authorize
        });
        if mode == "restore" && (saved || recovery && config) {
            self.inspect_preparation(true, None)?;
            self.auth_end(Code::Prepared, None);
            return Ok(());
        }
        if mode == "restore" && (self.connection["attemptId"].is_null() || config) {
            // A user-initiated restore returns the verified identity in its
            // reply. Only startup and browser flows report a pending job.
            return self.restore_identity(false);
        } else if !saved && !config {
            let recovering = self.connection["creationStarted"] == true
                && !self.connection["attemptId"].is_null();
            self.connection["configState"] = json!("preparing");
            if self.connection["attemptId"].is_null() {
                self.connection["attemptId"] = json!(self.id());
            }
            self.connection["creationStarted"] = json!(true);
            self.changed()?;
            self.schedule_connection(self.now(), Action::Provision { recovering });
        } else {
            self.schedule_connection(self.now(), Action::Begin { extension: None });
        }
        Ok(())
    }
    pub(crate) fn connection_handle(&mut self, method: &str, p: &V) -> Result<V> {
        if self.replacing_app() {
            match method {
                "connection.cancel" | "connection.disconnect" => {
                    self.return_to_original(SelectionEnd::Cancelled)?;
                    return Ok(V::Null);
                }
                "connection.confirmIdentity" => {
                    self.confirm_replacement()?;
                    return Ok(V::Null);
                }
                "connection.prepare" | "connection.archivePreparation" => {
                    return fail("conflict", "请先完成本次应用选择或返回原应用。");
                }
                _ => (),
            }
        }
        match method {
            "runtime.startup" => self.restore_startup()?,
            "connection.prepare" => {
                self.require_owned()?;
                if p["acceptIndependentStorage"] != true {
                    return fail("permission", "连接需要本人同意 Vesivo 独立保存配置与登录。");
                }
                self.profile_action(ProfileAction::Probe, self.cli_slot()?)?;
                let configured = self.has_config()?;
                self.connection["profile"] = json!(PROFILE);
                self.connection["independentStorageAccepted"] = json!(true);
                self.connection["sharedStorageAccepted"] = json!(false);
                if configured
                    && !matches!(
                        s(&self.connection["configState"]),
                        "preparing" | "remote_created_local_pending" | "recovery_required"
                    )
                {
                    self.connection["configState"] = json!("ready");
                }
                self.connection["reason"] = V::Null;
                self.changed()?;
            }
            "connection.start" => {
                if p.get("requireDpop")
                    .is_some_and(|v| v != true || p["mode"] == "restore")
                {
                    return Err(safe_error("validation"));
                }
                if let Err(e) = self.start_connection(s(&p["mode"]), p["requireDpop"] == true) {
                    if !self.connection_busy() {
                        self.auth_end(Code::error(&e.kind), None);
                    }
                    return Err(e);
                }
            }
            "connection.openBrowser" => {
                if !self.can_open() {
                    return fail("auth", "当前浏览器确认已过期，请先恢复已有结果。");
                }
                if self.connection["configState"] == "ready" {
                    self.auth_step(Stage::Browser);
                }
                let snapshot = self.snapshot()?;
                self.host.emit(json!({"event":"state","snapshot":snapshot}));
                return Ok(
                    json!({"snapshot":snapshot,"effect":{"openOfficialUrl":self.ephemeral["url"]}}),
                );
            }
            "connection.authorizeTools" => self.start_extension(p)?,
            "connection.complete" => {
                if self.feishu.job.is_some() {
                    return fail("conflict", "正在等待当前连接结果。");
                }
                if self.connection["configState"] != "ready"
                    || self.connection["oauthState"] != "waiting_browser"
                {
                    return fail("conflict", "当前没有待核对的飞书授权。");
                }
                if s(&self.ephemeral["deviceCode"]).is_empty()
                    || n(&self.ephemeral["expiresAtMs"]) <= self.now()
                {
                    self.auth_step(Stage::Wait);
                    if self.extension_pending() {
                        self.fail_extension(Code::Expired, "expired")?;
                        return Ok(V::Null);
                    }
                    self.auth_end(Code::Expired, None);
                    if self.replacing_app() {
                        self.return_to_original(SelectionEnd::Failed)?;
                        return Ok(V::Null);
                    }
                    self.connection["oauthState"] = json!("expired");
                    self.ephemeral = V::Null;
                    self.changed()?;
                    return fail("auth", "当前授权已过期，请先恢复已保存的登录。");
                }
                self.connection["oauthState"] = json!("polling");
                self.changed()?;
                self.schedule_connection(self.now(), Action::Complete);
            }
            "connection.confirmIdentity" => {
                let b = self.connection["pendingBinding"].clone();
                if b.is_null()
                    || self.connection["identityState"] != "awaiting_confirmation"
                    || !self.independent_ready()
                    || !verified_feishu_protection(&self.connection)
                    || b["configInstance"] != self.config_instance
                {
                    return fail("auth", "没有待确认的本人身份。");
                }
                let key = binding_key(&b)?;
                self.stop();
                self.confirm_store(&key, &b)?;
                self.set("activeKey", &json!(key))?;
                remove(&mut self.connection, "pendingBinding");
                remove(&mut self.connection, "pendingIndependentConfirmation");
                self.connection["identityState"] = json!("verified");
                self.connection["accountAlias"] = json!(format!("account-{}", &key[..12]));
                self.connection["reason"] = V::Null;
                self.changed()?;
            }
            "connection.cancel" => {
                if self.verified_connection()
                    || (self.connection["extension"].is_object()
                        && self.connection["identityState"] == "restoring")
                {
                    return fail("conflict", "本次授权已经结束。");
                }
                if self.extension_pending() {
                    self.fail_extension(Code::Cancelled, "cancelled")?;
                    return Ok(V::Null);
                }
                self.stop();
                if let Some(failure) = self.rollback_exchange()? {
                    self.login_failure(&failure)?;
                    return Ok(V::Null);
                }
                self.connection["oauthState"] = json!("cancelled");
                self.connection["canOpenBrowser"] = json!(false);
                self.connection["identityState"] = json!("unverified");
                remove(&mut self.connection, "pendingBinding");
                self.connection["reason"] = json!("已停止本次引导。取消不会撤销飞书服务端授权。");
                self.changed()?;
            }
            "connection.disconnect" => {
                self.stop();
                remove(&mut self.connection, "extension");
                self.forget_diagnostic_context();
                self.revoke_all(None)?;
                self.agent_clear(false)?;
                self.paused = true;
                self.set("paused", &json!(true))?;
                self.connection["identityState"] = json!("unverified");
                self.connection["oauthState"] = json!("disconnected");
                remove(&mut self.connection, "pendingBinding");
                self.connection["reason"] =
                    json!("本地连接已暂停，数据保留；未执行平台退出或撤权。");
                self.changed()?;
            }
            "connection.archivePreparation" => self.archive_preparation(p)?,
            "documents.resolveWiki" => return self.resolve_wiki(p),
            _ => return Err(safe_error("unsupported")),
        }
        Ok(V::Null)
    }

    pub(crate) fn connection_tick(&mut self) -> Result<()> {
        if self.sleeping || self.cancelled() || self.maintenance {
            return Ok(());
        }
        if !self.paused && self.interrupted_extension() {
            self.check_original("interrupted", true)?;
        } else if self.feishu.job.is_none()
            && self.extension_pending()
            && self.connection["oauthState"] == "waiting_browser"
            && n(&self.ephemeral["expiresAtMs"]) <= self.now()
        {
            self.fail_extension(Code::Expired, "expired")?;
        }
        if self.feishu.job.as_ref().is_none_or(|j| j.due > self.now()) {
            return Ok(());
        }
        let job = self.feishu.job.take().unwrap();
        if self.epoch != job.epoch || self.connection["sessionId"] != job.session {
            return Ok(());
        }
        let result = match job.action {
            Action::Restore => self.restore_identity(true),
            Action::Provision { recovering } => self.provision(recovering),
            Action::Poll(p) => self.poll_registration(p),
            Action::Begin { extension } => self.begin_authorization(extension),
            Action::Complete => self.complete_authorization(),
            Action::Waiting { saved, poll } => self.await_authorization(saved, poll),
        };
        if let Err(e) = result {
            if self.epoch != job.epoch || self.connection["sessionId"] != job.session {
                return Ok(());
            }
            if self.cancelled() {
                self.interrupt_connection();
                return self.changed();
            }
            if self.saved_auth() && self.connection["configState"] == "recovery_required" {
                self.auth_end(Code::error(&e.kind), None);
                return Ok(());
            }
            self.login_failure(&denied(&e.kind))?;
        }
        Ok(())
    }
    pub(super) fn login_failure(&mut self, r: &V) -> Result<()> {
        self.ephemeral = V::Null;
        self.feishu.job = None;
        let rollback = if matches!(s(&r["subtype"]), "dpop_config" | "dpop_mode") {
            None
        } else {
            self.rollback_exchange()?
        };
        let r = rollback.as_ref().unwrap_or(r);
        let (state, mut reason) = problem(r);
        let bearer = r["subtype"] == "dpop_issuance" && r["reason"] == "bearer_issued";
        if self.extension_pending() {
            let subtype = s(&r["subtype"]);
            if (!subtype.starts_with("dpop_") || subtype == "dpop_issuance")
                && subtype != "challenge_required"
                && r["reason"] != "login_identity_mismatch"
                && verified_feishu_protection(&self.connection)
                && self.original_binding().is_ok()
            {
                let cause = if bearer {
                    "bearer"
                } else if state == "expired" {
                    "expired"
                } else if state == "declined_by_owner" {
                    "declined"
                } else {
                    "failed"
                };
                return self.fail_extension(Code::login(r), cause);
            }
            // A protection or identity failure needs explicit repair.
            self.connection["extension"]["recovery"] = json!("blocked");
        }
        self.auth_problem(r);
        if self.replacing_app()
            && (self.connection["configState"] == "ready"
                || matches!(state, "expired" | "declined_by_owner"))
        {
            let outcome = if bearer && self.candidate_configured() {
                SelectionEnd::BothBearer
            } else {
                SelectionEnd::Failed
            };
            return self.return_to_original(outcome);
        }
        let c = &mut self.connection;
        remove(c, "canRecheckDpop");
        remove(c, "dpopFailure");
        remove(c, "bearerIssued");
        if bearer {
            c["bearerIssued"] = json!(true);
        }
        let sub = s(&r["subtype"]);
        if sub.starts_with("dpop_") {
            c["identityState"] = json!("unverified");
            match sub {
                "dpop_unbound" => c["dpopFailure"] = json!("saved"),
                "dpop_issuance" => c["dpopFailure"] = json!("issuance"),
                "dpop_readback" => c["dpopFailure"] = json!("readback"),
                "dpop_required" => c["dpopFailure"] = json!("unknown"),
                _ => (),
            }
            if matches!(
                sub,
                "dpop_clock_sync_failed"
                    | "dpop_key_unavailable"
                    | "dpop_key_missing"
                    | "dpop_token_rejected"
                    | "dpop_proof_failed"
                    | "dpop_metadata"
                    | "dpop_config"
                    | "dpop_mode"
            ) {
                c["canRecheckDpop"] = json!(true);
            }
        }
        if c["identityState"] == "restoring" {
            c["identityState"] = json!("unverified");
        }
        if c["configState"] != "ready" && yes(&c["creationStarted"]) {
            c["configState"] = json!("recovery_required");
            reason.push_str(" 已保留同一准备记录，请先恢复已有结果。");
        }
        c["oauthState"] = json!(state);
        c["reason"] = json!(reason);
        if r["missingScopes"].is_array() {
            c["scopeMissing"] = r["missingScopes"].clone();
        }
        self.changed()
    }
    fn restore_identity(&mut self, startup: bool) -> Result<()> {
        self.auth_step(Stage::Config);
        // A crash may have interrupted the temporary switch. Undo only our
        // own change on the original application, before checking its login.
        if let Some(failure) = self.rollback_exchange()? {
            return self.login_failure(&failure);
        }
        // Manual repair can strengthen a bound login. Only a new grant
        // may change a strict configuration to preferred.
        let policy = if startup || dpop_mode(&self.connection) == "preferred" {
            ProfilePolicy::Check
        } else {
            ProfilePolicy::Configure
        };
        if self.ensure_dpop_mode(policy)? {
            self.bind_identity(startup, None)?;
        }
        Ok(())
    }
    pub(super) fn begin_authorization(&mut self, extension: Option<Vec<String>>) -> Result<()> {
        self.auth_step(Stage::Config);
        let saved = self.saved_auth();
        if saved {
            self.inspect_preparation(false, None)?
        }
        let policy = if extension.is_some() {
            ProfilePolicy::Check
        } else {
            ProfilePolicy::Configure
        };
        if !self.ensure_dpop_mode(policy)? {
            return Ok(());
        }
        if saved {
            self.inspect_preparation(false, None)?
        }
        self.connection["configState"] = json!("ready");
        let app = json!(self.configured_app()?);
        if !self.matches_authorization_app(&app) {
            return self.login_failure(&json!({"kind":"auth","subtype":"dpop_config"}));
        }
        self.connection["authorizationApp"] = app;
        self.auth_app(s(&self.connection["authorizationApp"]));
        // A fresh app must not inherit any optional capabilities from a
        // previous account. A renewed grant for the same app keeps them.
        let scopes = match extension {
            Some(scopes) => scopes,
            None if !self.replacing_app()
                && self.connection["pendingBinding"].is_null()
                && self.binding()?["appId"] == self.connection["authorizationApp"] =>
            {
                retained_scopes(&self.connection["scopeGranted"])
            }
            None => READ_SCOPES.iter().map(|x| x.to_string()).collect(),
        };
        let login = self.cli("beginLogin", &json!({"scopes":scopes}))?;
        self.running_connection()?;
        if login["ok"] != true {
            return self.login_failure(&login);
        }
        if login["type"] == "pending" {
            if official_url(s(&login["url"])).is_none()
                || !(1..=3600).contains(&n(&login["expiresIn"]))
                || s(&login["deviceCode"]).is_empty()
                || (cfg!(windows) && !uuid(&login["deviceCode"]))
            {
                return self.login_failure(&denied("protocol"));
            }
            self.ephemeral = json!({"deviceCode":login["deviceCode"],"url":login["url"],"expiresAtMs":self.now()+n(&login["expiresIn"])*1000});
            self.connection["oauthState"] = json!("waiting_browser");
            self.connection["reason"] = V::Null;
            self.changed()
        } else {
            self.apply_login(&login)
        }
    }
    fn complete_authorization(&mut self) -> Result<()> {
        let saved = self.saved_auth();
        if saved {
            self.inspect_preparation(false, None)?
        }
        if !self.ensure_dpop_mode(ProfilePolicy::Exchange)? {
            return Ok(());
        }
        if saved {
            self.inspect_preparation(false, None)?
        }
        self.running_connection()?;
        self.auth_step(Stage::Wait);
        let poll = self
            .host
            .wait_login(s(&self.ephemeral["deviceCode"]), self.cli_slot()?)?;
        self.await_authorization(saved, poll)
    }
    pub(super) fn await_authorization(&mut self, saved: bool, mut poll: LoginWait) -> Result<()> {
        self.running_connection()?;
        let Some(r) = poll()? else {
            self.schedule_connection(self.now() + 200, Action::Waiting { saved, poll });
            return Ok(());
        };
        self.running_connection()?;
        self.auth_exchange_id(&r["feishuLogId"]);
        if r["ok"] != true {
            if r["kind"] == "auth" && s(&r["subtype"]).starts_with("dpop_") {
                self.auth_step(Stage::Exchange);
            }
            if r["kind"] == "auth" && r["subtype"] == "dpop_required" {
                return self.login_failure(
                    &json!({"kind":"auth","subtype":"dpop_issuance","reason":r["reason"]}),
                );
            }
            return self.login_failure(&r);
        }
        if saved {
            self.inspect_preparation(false, None)?
        }
        self.apply_login(&r)
    }
    fn apply_login(&mut self, r: &V) -> Result<()> {
        self.auth_step(Stage::Exchange);
        if r["type"] != "complete"
            || !valid_id(&r["userOpenId"], "ou_")
            || !r["missing"].is_array()
            || !r["granted"].is_array()
        {
            return self.login_failure(&denied("protocol"));
        }
        self.ephemeral = V::Null;
        let extension = self.extension_pending();
        if extension && self.original_binding()?["userOpenId"] != r["userOpenId"] {
            return self.reject_identity();
        }
        let c = &mut self.connection;
        c["oauthState"] = json!(if items(&r["missing"]).is_empty() {
            "complete"
        } else {
            "partial"
        });
        // Keep the original user's grants and endpoint denials until the
        // receipt has also passed the app, identity and protection checks.
        if !extension {
            c["displayName"] = r["displayName"].clone();
            remove(c, "reactionDeniedFor");
            remove(c, "searchDeniedFor");
            c["scopeGranted"] = r["granted"].clone();
            c["scopeMissing"] = r["missing"].clone();
        }
        // The device code is single-use. Keep a private, short-lived
        // correlation value so a manual restore can resume only the matching
        // receipt if the network fails during the userInfo check.
        let mut receipt = json!({"issued":r["refreshIssued"],"expiresAt":r["expiresAt"],
            "status":"reported","loginTag":digest(&json!([c["authorizationApp"],r["userOpenId"]]))});
        retain_protection_floor(&mut receipt, &c["refresh"]);
        c["refresh"] = receipt;
        self.changed()?;
        self.bind_identity(false, r["userOpenId"].as_str())
    }
    fn reject_identity(&mut self) -> Result<()> {
        self.auth_end(Code::IdentityMismatch, None);
        if self.replacing_app() {
            return self.return_to_original(SelectionEnd::Failed);
        }
        if self.extension_pending() {
            self.connection["extension"]["recovery"] = json!("blocked");
        }
        self.stop();
        if let Some(failure) = self.rollback_exchange()? {
            return self.login_failure(&failure);
        }
        self.connection["identityState"] = json!("mismatch");
        self.connection["reason"] = json!("网页确认与当前本人身份不一致，请重新核对。");
        self.changed()
    }
    fn bind_identity(&mut self, startup: bool, expected: Option<&str>) -> Result<()> {
        let original = if self.connection["extension"].is_object() {
            match self.original_binding() {
                Ok(bound) => Some(bound),
                Err(_) => return self.reject_identity(),
            }
        } else {
            None
        };
        let expected = original.as_ref().map(|b| s(&b["userOpenId"])).or(expected);
        let r = self.identify_login(expected)?;
        self.running_connection()?;
        if r["reason"] == "login_identity_mismatch" {
            return self.reject_identity();
        }
        if r["ok"] != true {
            self.connection["identityState"] = json!("unverified");
            if expected.is_some() && matches!(s(&r["subtype"]), "dpop_required" | "dpop_unbound") {
                return self.login_failure(&json!({"kind":"auth","subtype":"dpop_readback"}));
            }
            return self.login_failure(&r);
        }
        let data = &r["data"];
        let b = binding(data, self.binding_instance());
        let key = binding_key(&b)?;
        if expected.is_some_and(|v| v != b["userOpenId"])
            || original.as_ref().is_some_and(|bound| bound != &b)
        {
            return self.reject_identity();
        }
        if (original.is_some() || preferred_receipt(&self.connection))
            && !self.ensure_dpop_mode(ProfilePolicy::Check)?
        {
            return Ok(());
        }
        if self.saved_auth() {
            self.inspect_preparation(false, Some(s(&data["appId"])))?;
        }
        // Commit the actual credential only after the receipt, independent
        // profile and owner checks. A new DPoP login is pinned for ordinary
        // use and refresh, even though the exchange allowed either type.
        if bearer(data) && preferred_receipt(&self.connection) {
            let c = &mut self.connection;
            c["dpopMode"] = json!("preferred");
            remove(c, "dpopPinned");
            if let Some(level) = c["refresh"].get("minimumDpopLevel") {
                c["previousDpopLevel"] = level.clone();
            }
        } else if !bearer(data) && dpop_mode(&self.connection) == "preferred" {
            self.connection["dpopMode"] = json!("required");
            self.connection["refresh"] = refresh_metadata(data);
            if !self.ensure_dpop_mode(ProfilePolicy::Configure)? {
                return Ok(());
            }
        }
        let replacing = self.replacing_app();
        if replacing && !self.candidate_matches(&data["appId"]) {
            self.auth_end(Code::IdentityMismatch, None);
            return self.return_to_original(SelectionEnd::Failed);
        }
        let old = self.active_key()?;
        {
            let c = &mut self.connection;
            c["configState"] = json!("ready");
            remove(c, "preferredGrant");
            if !bearer(data) {
                remove(c, "previousDpopLevel");
            }
            remove(c, "savedConfigurationAuthorization");
            if original.is_some() && c["extension"]["recovery"].is_null() {
                remove(c, "reactionDeniedFor");
                remove(c, "searchDeniedFor");
            }
            c["scopeGranted"] = effective_scopes(c, &key, &data["scopes"]);
            sync_read_permissions(c);
            c["refresh"] = refresh_metadata(data);
            remove(c, "canRecheckDpop");
            remove(c, "dpopFailure");
            if !replacing {
                remove(c, "authorizationApp");
            }
            remove(c, "multipleBearer");
            if data["displayName"].is_string() {
                c["displayName"] = data["displayName"].clone();
            } else if old != key && expected.is_none() {
                c["displayName"] = V::Null;
            }
            c["reason"] = V::Null;
        }
        if original.is_some() {
            self.finish_extension();
        }
        // The login check has completed. Keep its record with the identified
        // owner. It is not visible in the anonymous history before confirmation.
        self.auth_end(Code::Ok, Some(&key));
        if !replacing && !old.is_empty() && old != key {
            self.stop();
            self.revoke_all(None)?;
            self.paused = true;
            self.set("paused", &json!(true))?;
            self.connection["reason"] =
                json!("检测到不同账号，旧选择和许可已停止。确认后为此账号建立独立范围。");
        }
        self.connection["accountAlias"] = json!(format!("account-{}", &key[..12]));
        if !replacing && old == key && !yes(&self.connection["pendingIndependentConfirmation"]) {
            self.connection["identityState"] = json!("verified");
            remove(&mut self.connection, "pendingBinding");
        } else {
            self.connection["identityState"] = json!("awaiting_confirmation");
            self.connection["pendingBinding"] = b;
        }
        self.changed()?;
        if !startup {
            let _ = self.finalize_config(s(&data["appId"]));
        }
        if self.verified_connection() && !self.cancelled() {
            self.recheck_inbox()?;
            self.agent_kick();
        }
        Ok(())
    }
    pub(super) fn search_scope_denied(&mut self) -> Result<()> {
        self.inbox_scope_denied("searchDeniedFor", MESSAGE_SEARCH)
    }
    pub(crate) fn reaction_scope_denied(&mut self) -> Result<()> {
        self.inbox_scope_denied("reactionDeniedFor", REACTION_READ)
    }
    fn inbox_scope_denied(&mut self, marker: &str, denied: &str) -> Result<()> {
        self.connection[marker] = json!(self.active_key()?);
        if let Some(scopes) = self.connection["scopeGranted"].as_array_mut() {
            scopes.retain(|scope| scope != denied);
        }
        sync_read_permissions(&mut self.connection);
        self.changed()
    }
    pub(crate) fn assert_current_binding(&mut self) -> Result<()> {
        self.require_identity()?;
        let expected = self.active_key()?;
        let r = self.identify()?;
        self.running_connection()?;
        if r["ok"] != true {
            if s(&r["subtype"]).starts_with("dpop_") {
                self.login_failure(&r)?;
                return fail("auth", s(&self.connection["reason"]));
            }
            let reason = problem(&r).1;
            self.connection["reason"] = json!(reason);
            if kind(&r) == "auth" {
                self.report_binding_failure(&r);
                self.connection["identityState"] = json!("unverified");
            }
            self.changed()?;
            return fail(kind(&r), reason);
        }
        if binding_key(&binding(&r["data"], &self.config_instance))? != expected {
            self.stop();
            self.revoke_all(None)?;
            self.connection["identityState"] = json!("mismatch");
            self.connection["reason"] = json!("当前账号绑定已改变，旧范围已停止。");
            self.changed()?;
            return fail("auth", "账号绑定已改变，请恢复连接并确认本人身份。");
        }
        // A successful userInfo call can rotate an expiring token. Even if
        // the grants are unchanged the previous expiry must not stay cached.
        let refresh = refresh_metadata(&r["data"]);
        let granted = effective_scopes(&self.connection, &expected, &r["data"]["scopes"]);
        if granted != self.connection["scopeGranted"] || refresh != self.connection["refresh"] {
            let c = &mut self.connection;
            c["refresh"] = refresh;
            c["scopeGranted"] = granted;
            sync_read_permissions(c);
            self.changed()?;
        }
        Ok(())
    }
    pub(crate) fn reset_feishu(&mut self, erase: bool) -> Result<()> {
        let action = if self.external_profile["state"] == "ready" {
            ProfileAction::Reset
        } else {
            ProfileAction::Clear
        };
        self.profile_action(action, None)?;
        self.forget_diagnostic_context();
        self.profile_instance = self.id();
        self.set("externalProfileInstance", &json!(self.profile_instance))?;
        if erase {
            self.config_instance = self.id();
            self.set("configInstance", &json!(self.config_instance))?;
        }
        self.connection = initial(&self.profile_instance);
        self.connection["reason"] =
            json!("Vesivo 自己的飞书登录、配置和本地许可已清除；平台授权未撤销。");
        Ok(())
    }
}
