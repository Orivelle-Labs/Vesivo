use super::*;
use std::sync::LazyLock;
pub const UPDATE_CONNECTION: &str = "请先完成或取消飞书连接和授权，再安装更新。";
pub const UPDATE_SLEEP: &str = "电脑正在休眠，请在唤醒后重新安装更新。";
static CONTRACT: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("contract.json")).expect("compiled worker contract")
});

pub fn internal_method(method: &str) -> bool {
    items(&CONTRACT["internal"]).iter().any(|m| m == method)
}
/// Only these directions restrict existing activity. Resuming, enabling or
/// replacing a policy always requires an exact, fresh client revision.
pub fn protective_control(method: &str, params: &V) -> bool {
    match method {
        "runtime.pause" | "reading.pause" => params["paused"] == true,
        "agent.configure" | "reading.mentions" => params["enabled"] == false,
        "agent.takeover" => params["takenOver"] == true,
        "tasks.control" | "tasks.delegate" => matches!(s(&params["action"]), "pause" | "cancel"),
        "reading.revoke" | "agent.policy.revoke" => true,
        _ => false,
    }
}
// An uninterrupted stretch of collector bookkeeping is safe only for these
// commands. Explicitly classify every product write. New commands default to
// exact revision until the contract test is updated with their decision.
#[derive(Clone, Copy, PartialEq)]
enum Admission {
    Exact,
    Collector,
    ManualPreview,
}

fn admission(method: &str, params: &V) -> Option<Admission> {
    use Admission::*;
    let action = s(&params["action"]);
    Some(match method {
        "communication.save"
        | "communication.resolve"
        | "preferences.save"
        | "chats.discover"
        | "chats.markRead"
        | "chats.pin"
        | "memory.save"
        | "memory.organize"
        | "memory.resolve"
        | "tasks.local"
        | "tasks.capture"
        | "tasks.handled"
        | "tasks.inbox"
        | "tasks.deleteCompleted"
        | "tasks.create"
        | "tasks.update"
        | "agent.focusSave"
        | "agent.focusAction"
        | "agent.learning" => Collector,
        "memory.manage" => match action {
            "confirm" | "dismiss" | "disable" => Collector,
            "global" | "chat" | "enable" if params.get("memoryVersion").is_some() => Collector,
            _ => Exact,
        },
        "agent.learnNow" if params.get("selection").is_some() => Collector,
        "agent.learnNow" => ManualPreview,
        "chats.update" if matches!(s(&params["decision"]), "denied" | "revoked") => Collector,
        "tasks.control" if action == "complete" => Collector,
        "tasks.delegate" => match action {
            // Confirmation still checks the reviewed task version, recipient,
            // permissions and message evidence before reserving a send.
            "plan" | "confirm" | "dismiss" | "pause" | "cancel" | "decline" | "readFeedback"
            | "reviewFeedback" | "continue" => Collector,
            _ => Exact,
        },
        "agent.focusManage" if action == "remove" => Collector,
        "runtime.pause"
        | "reading.pause"
        | "reading.mentions"
        | "agent.configure"
        | "agent.takeover"
        | "tasks.control"
        | "reading.revoke"
        | "agent.policy.revoke"
            if protective_control(method, params) =>
        {
            Collector
        }
        "runtime.pause"
        | "reading.pause"
        | "reading.mentions"
        | "agent.configure"
        | "agent.takeover"
        | "tasks.control"
        | "chats.update"
        | "agent.focusManage"
        | "agent.replies"
        | "agent.drafts"
        | "agent.policy.save"
        | "agent.policy.inherit"
        | "approvals.decide"
        | "connection.prepare"
        | "connection.start"
        | "connection.openBrowser"
        | "connection.complete"
        | "connection.confirmIdentity"
        | "connection.cancel"
        | "connection.disconnect"
        | "connection.archivePreparation"
        | "connection.authorizeTools"
        | "documents.resolveWiki"
        | "reading.inbox"
        | "reading.grant"
        | "reading.run"
        | "data.deleteBodies"
        | "data.clearConfiguration"
        | "data.eraseAll"
        | "memory.delete"
        | "native.bump" => Exact,
        _ => return None,
    })
}

impl Service {
    fn current_for(&self, method: &str, params: &V, expected: i64, current: i64) -> bool {
        if expected >= current {
            return expected == current;
        }
        match admission(method, params).unwrap_or(Admission::Exact) {
            Admission::Exact => false,
            Admission::Collector => self.only_read_progress(expected, current),
            Admission::ManualPreview => self
                .agent
                .manual_preview
                .borrow()
                .as_ref()
                .is_some_and(|preview| expected >= preview.since),
        }
    }
}

#[test]
fn every_product_write_has_an_explicit_revision_policy() {
    for method in CONTRACT["fields"].as_object().unwrap().keys() {
        if needs_receipt(method) {
            assert!(admission(method, &json!({})).is_some(), "classify {method}");
        }
    }
    assert!(admission("not.a.command", &json!({})).is_none());
}
fn read_only(method: &str) -> bool {
    items(&CONTRACT["readOnly"]).iter().any(|m| m == method)
}
fn keys(v: &V, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}
fn validate(r: &V, internal: bool) -> Result<()> {
    let m = s(&r["method"]);
    let p = &r["params"];
    let fields = &CONTRACT["fields"][m];
    if !keys(r, &["method", "params", "requestId", "expectedRevision"])
        || !stable_id(&r["requestId"])
        || !fields.is_array()
        || internal_method(m) && !internal
    {
        return fail("validation", "不支持的客户端操作。");
    }
    if !p
        .as_object()
        .is_some_and(|o| o.keys().all(|k| items(fields).iter().any(|v| v == k)))
    {
        return fail("validation", "操作包含不支持的字段。");
    }
    if m.starts_with("diagnostics.") && r.get("expectedRevision").is_some() {
        return Err(safe_error("validation"));
    }
    if m == "connection.archivePreparation"
        && (!yes(&p["confirm"])
            || s(&p["attemptId"]).len() != 36
            || uuid::Uuid::parse_str(s(&p["attemptId"])).is_err())
    {
        return fail("validation", "请明确确认归档当前连接准备。");
    }
    if m == "memory.organize"
        && (!stable_id(&p["memoryVersion"])
            || s(&p["modelFingerprint"]).len() != 64
            || !s(&p["modelFingerprint"])
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
    {
        return fail("validation", "请核对学习模型与记忆版本。");
    }
    if m.starts_with("communication.") && !valid_communication_request(m, p) {
        return fail("validation", "请核对沟通偏好和称呼内容。");
    }
    if m == "memory.resolve" && !valid_memory_resolution(p) {
        return fail("validation", "请核对本组整理建议和操作。");
    }
    if m == "chats.pin" && !valid_chat_pin(p) {
        return fail("validation", "请核对置顶群和时长。");
    }
    if m == "memory.manage"
        && let Some(version) = p.get("memoryVersion")
        && (!stable_id(version)
            || !stable_id(&p["memoryId"])
            || !matches!(s(&p["action"]), "enable" | "disable" | "global" | "chat"))
    {
        return fail("validation", "请核对记忆版本。");
    }
    if needs_receipt(m)
        && !r["expectedRevision"]
            .as_u64()
            .is_some_and(|v| v <= 9_007_199_254_740_991)
    {
        return fail("conflict", "状态已变化，请刷新后再确认。");
    }
    Ok(())
}
fn needs_receipt(m: &str) -> bool {
    // Diagnostic preferences and clearing have a separate local version.
    // No diagnostic command can claim an operation receipt or change the
    // business revision, including while an authorization is in progress.
    m == "native.bump"
        || !read_only(m)
            && !internal_method(m)
            && !matches!(m, "diagnostics.configure" | "diagnostics.clear")
}
fn validate_model(v: &V) -> bool {
    v.is_null()
        || keys(
            v,
            &[
                "fingerprint",
                "keyConfigured",
                "ready",
                "protocol",
                "hardOutputTokenLimit",
                "requiresReportedUsage",
            ],
        ) && s(&v["fingerprint"]).len() == 64
            && s(&v["fingerprint"])
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && (v.get("protocol").is_none()
                || matches!(
                    s(&v["protocol"]),
                    "openai-chat-completions"
                        | "openai-responses"
                        | "chatgpt"
                        | "codex-app-server"
                        | "codex-cli"
                ))
            && (v["ready"].is_boolean() || v["keyConfigured"].is_boolean())
            && [
                "ready",
                "keyConfigured",
                "hardOutputTokenLimit",
                "requiresReportedUsage",
            ]
            .iter()
            .all(|k| v.get(k).is_none_or(V::is_boolean))
            && (!matches!(s(&v["protocol"]), "codex-cli" | "openai-chat-completions")
                || v["ready"] == false)
            && (!matches!(s(&v["protocol"]), "chatgpt" | "codex-app-server")
                || v["ready"].is_boolean()
                    && v["hardOutputTokenLimit"] == false
                    && v["requiresReportedUsage"] == true
                    && v.get("keyConfigured").is_none())
}
impl Service {
    pub fn handle(&mut self, r: &V, internal: bool) -> V {
        let id = if stable_id(&r["requestId"]) {
            s(&r["requestId"])
        } else {
            "invalid"
        };
        let mut claimed = false;
        let mut memory_trace = None;
        // Only these two checks run before registration and may authorize the
        // client to re-evaluate the original click. A domain conflict, a claimed
        // receipt or an uncertain result must never carry this signal.
        let mut rejected_before_claim = None;
        let result = (|| -> Result<(V, bool)> {
            validate(r, internal)?;
            let m = s(&r["method"]);
            let p = &r["params"];
            if !read_only(m) {
                if self.stopping && !matches!(m, "runtime.sleep" | "runtime.shutdown") {
                    return fail("process", "客户端正在退出，新的动作已停止。");
                }
                if (self.maintenance || self.prepared_update.is_some())
                    && !(m == "runtime.prepareUpdate"
                        && self.prepared_update.as_deref() == Some(id))
                    && !matches!(
                        m,
                        "runtime.shutdown"
                            | "runtime.cancelUpdate"
                            | "runtime.sleep"
                            | "runtime.wake"
                            | "native.modelChanged"
                    )
                    && !(m == "runtime.pause" && yes(&p["paused"]))
                {
                    return fail("conflict", "正在清理本机数据或安装更新。");
                }
            }
            if needs_receipt(m) {
                memory_trace = diagnostics::Trace::memory(m, s(&p["action"]), self.now());
                let hash = digest(&json!({"method":m,"params":p}));
                let old = self
                    .db
                    .query_row(
                        "SELECT method,digest,status,error_kind FROM requests WHERE request_id=?",
                        [id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, String>(2)?,
                                row.get::<_, Option<String>>(3)?,
                            ))
                        },
                    )
                    .optional()?;
                if let Some((method, prev, status, kind)) = old {
                    if method != m || prev != hash {
                        return fail("conflict", "同一请求标识不能用于其他操作。");
                    }
                    if status == "started" {
                        return fail("conflict", "这项操作仍在进行，请等待当前结果。");
                    }
                    if status != "complete" {
                        return fail(
                            kind.as_deref().unwrap_or("unknown"),
                            "上次操作未完成，请刷新后用新的操作核对。",
                        );
                    }
                    if m == "connection.archivePreparation"
                        && !self.connection["attemptId"].is_null()
                    {
                        return fail(
                            "conflict",
                            "当前连接准备已变化，旧归档请求不能作用于新的准备。",
                        );
                    }
                    return Ok((self.snapshot()?, true));
                }
                self.atomic(|| {
                    let expected = n(&r["expectedRevision"]);
                    let current = self.revision()?;
                    if !self.current_for(m, p, expected, current) {
                        rejected_before_claim = Some("stale_revision");
                        return fail("conflict", "状态已变化，请刷新后再确认。");
                    }
                    if m == "memory.manage"
                        && let Some(version) = p.get("memoryVersion")
                        && s(version) != self.memory_version.borrow().as_str()
                    {
                        rejected_before_claim = Some("memory_changed");
                        return fail("conflict", "记忆已更新，请重新核对。");
                    }
                    self.db.execute(
                        "INSERT INTO requests VALUES (?,?,?,'started',NULL,?)",
                        params![id, m, hash, self.now()],
                    )?;
                    self.bump()
                })?;
                claimed = true;
                // Never carry a preview across another explicit mutation.
                if m != "agent.learnNow" {
                    self.agent.manual_preview.take();
                }
            }
            let mut data = self.dispatch(id, m, p)?;
            // A queued request has no final outcome until the model returns.
            if m == "memory.organize" && yes(&data["memoryOrganization"]["running"]) {
                memory_trace = None;
            }
            if data.is_null() {
                data = self.snapshot()?
            }
            if claimed {
                self.db.execute(
                    "UPDATE requests SET status='complete' WHERE request_id=?",
                    [id],
                )?;
            }
            Ok((data, false))
        })();
        if (claimed || rejected_before_claim.is_some())
            && let Some(trace) = memory_trace
        {
            self.memory_diagnostic(trace, id, rejected_before_claim, result.as_ref().err());
        }
        let rev = self.revision().unwrap_or(0);
        match result {
            Ok((data, dup)) => {
                let mut reply = json!({"requestId":id,"ok":true,"revision":rev,"data":data});
                if dup {
                    reply["duplicate"] = json!(true)
                }
                reply
            }
            Err(err) => {
                if claimed {
                    let _=self.db.execute("UPDATE requests SET status='failed',error_kind=? WHERE request_id=? AND status='started'",params![err.kind,id]);
                }
                let mut reply = json!({"requestId":id,"ok":false,"revision":rev,"error":err});
                if !claimed && let Some(code) = rejected_before_claim {
                    reply["error"]["code"] = json!(code);
                }
                reply
            }
        }
    }
    fn dispatch(&mut self, id: &str, m: &str, p: &V) -> Result<V> {
        match m {
            "snapshot" => return self.snapshot(),
            _ if m.starts_with("diagnostics.") => return self.diagnostics_handle(m, p),
            "runtime.startup" | "documents.resolveWiki" => return self.connection_handle(m, p),
            "runtime.pause" => {
                let pause = p["paused"]
                    .as_bool()
                    .ok_or_else(|| Error::new("validation", "暂停状态无效。"))?;
                if pause {
                    self.stop()
                }
                self.paused = pause;
                self.set("paused", &p["paused"])?;
                if !pause {
                    self.agent_kick();
                }
                self.changed()?;
            }
            "preferences.save" => {
                if !matches!(s(&p["appearance"]), "light" | "dark" | "system")
                    || !p["defaultMarker"].is_boolean()
                    || p.get("automaticUpdates").is_some_and(|v| !v.is_boolean())
                    || p.get("closeBehavior")
                        .is_some_and(|v| !matches!(s(v), "keep_running" | "quit"))
                {
                    return fail("validation", "偏好设置无效。");
                }
                self.preferences = merged(self.preferences.clone(), p);
                self.set("preferences", &self.preferences)?;
                self.changed()?;
            }
            "native.bump" => self.changed()?,
            "native.modelChanged" => {
                if p.get("model").is_none_or(|v| !validate_model(v)) {
                    return fail("validation", "原生模型元数据无效。");
                }
                self.stop();
                self.model = p["model"].clone();
                self.changed()?;
            }
            "runtime.sleep" | "runtime.wake" => {
                self.sleeping = m == "runtime.sleep";
                if self.sleeping {
                    self.stop()
                }
                let old = self.get("powerEvents", V::Null)?;
                self.set("powerEvents",&json!({"sleepCount":n(&old["sleepCount"])+i64::from(self.sleeping),"wakeCount":n(&old["wakeCount"])+i64::from(!self.sleeping),"lastEvent":&m[8..],"lastEventAtMs":self.now()}))?;
                self.changed()?;
                if !self.sleeping {
                    self.agent_kick();
                }
            }
            "runtime.prepareUpdate" => {
                if self.sleeping {
                    return fail("conflict", UPDATE_SLEEP);
                }
                if self.connection_busy() && !self.restoring_connection() {
                    return fail("conflict", UPDATE_CONNECTION);
                }
                if self.maintenance
                    || self.stopping
                    || self
                        .db
                        .exists("SELECT 1 FROM requests WHERE status='started' LIMIT 1", [])?
                {
                    return fail("conflict", "仍有活动正在进行，请稍后再安装更新。");
                }
                // Unlike data maintenance this reservation is owned by the
                // installer alone. A late cancellation must never clear a
                // database recovery barrier, including one raised by restore.
                self.prepared_update = Some(id.to_owned());
                let ready = !self.restoring_connection() && !self.update_batches_pending();
                return Ok(json!({"ready":ready}));
            }
            "runtime.cancelUpdate" => {
                // A timeout can leave an old release queued behind a retry.
                // It may release only the update that acquired this barrier.
                if !stable_id(&p["prepareId"])
                    || self.prepared_update.as_deref() != p["prepareId"].as_str()
                {
                    return fail("conflict", "本次更新准备已结束。");
                }
                self.prepared_update = None;
                return Ok(json!({"released":true}));
            }
            "runtime.shutdown" => {
                self.stopping = true;
                self.stop()
            }
            _ if m.starts_with("connection.") => return self.connection_handle(m, p),
            _ if matches!(m.split('.').next(), Some("chats" | "reading" | "data")) => {
                return self.inbox_handle(m, p);
            }
            _ => {
                let mut v = self.agent_handle(m, p)?;
                if !read_only(m) {
                    let mut snapshot = self.snapshot()?;
                    if m == "tasks.deleteCompleted" {
                        // The deletion and revision were committed together.
                        // Either the state event or the reply may reach Vue first.
                        snapshot["taskChange"] = v;
                        self.host.emit(json!({"event":"state","snapshot":snapshot}));
                    } else if matches!(m, "tasks.local" | "tasks.create" | "tasks.delegate") {
                        snapshot["taskChange"] = v;
                    } else if m == "memory.organize" {
                        snapshot["memoryOrganization"] = v;
                    } else if m == "communication.resolve" && !v.is_null() {
                        snapshot["communicationChange"] = v;
                    } else if m == "memory.resolve" {
                        snapshot["memoryResolution"] = v;
                    }
                    return Ok(snapshot);
                }
                if m == "tasks.get" {
                    self.task_usage(&mut v)?
                }
                if matches!(m, "tasks.list" | "tasks.work")
                    && let Some(rows) = v["tasks"].as_array_mut()
                {
                    for t in rows {
                        self.task_usage(t)?
                    }
                }
                return Ok(v);
            }
        }
        Ok(V::Null)
    }
}
