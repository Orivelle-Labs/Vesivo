use super::*;
use std::sync::LazyLock;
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
        "agent.configure" => params["enabled"] == false,
        "agent.takeover" => params["takenOver"] == true,
        "tasks.control" => matches!(s(&params["action"]), "pause" | "cancel"),
        "reading.revoke" | "agent.policy.revoke" => true,
        _ => false,
    }
}
// Only an uninterrupted span of inbox bookkeeping is interchangeable with
// the state the owner saw. Keep grants, approvals, resumptions, deletion
// and all new commands on the exact revision check by default.
fn accepts_read_progress(method: &str, params: &V) -> bool {
    match method {
        "preferences.save" | "chats.discover" | "chats.markRead" | "memory.save"
        | "tasks.local" | "tasks.capture" | "tasks.handled" | "tasks.inbox" | "tasks.create"
        | "tasks.update" | "agent.focusSave" | "agent.focusAction" => true,
        "agent.learnNow" => params.get("selection").is_some(),
        "chats.update" => matches!(s(&params["decision"]), "denied" | "revoked"),
        "memory.manage" => matches!(s(&params["action"]), "confirm" | "dismiss" | "disable"),
        _ => protective_control(method, params),
    }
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
    if m == "connection.archivePreparation"
        && (!yes(&p["confirm"])
            || s(&p["attemptId"]).len() != 36
            || uuid::Uuid::parse_str(s(&p["attemptId"])).is_err())
    {
        return fail("validation", "请明确确认归档当前连接准备。");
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
    m == "native.bump" || !read_only(m) && !internal_method(m)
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
        let result = (|| -> Result<(V, bool)> {
            validate(r, internal)?;
            let m = s(&r["method"]);
            let p = &r["params"];
            if !read_only(m) {
                if self.stopping && !matches!(m, "runtime.sleep" | "runtime.shutdown") {
                    return fail("process", "客户端正在退出，新的动作已停止。");
                }
                if self.maintenance
                    && !matches!(
                        m,
                        "runtime.shutdown"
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
                    let same_preview = m == "agent.learnNow"
                        && p.get("selection").is_none()
                        && expected < current
                        && self
                            .agent
                            .manual_preview
                            .borrow()
                            .as_ref()
                            .is_some_and(|p| expected >= p.since);
                    if expected != current
                        && !same_preview
                        && !(accepts_read_progress(m, p)
                            && self.only_read_progress(expected, current))
                    {
                        return fail("conflict", "状态已变化，请刷新后再确认。");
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
            let mut data = self.dispatch(m, p)?;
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
                json!({"requestId":id,"ok":false,"revision":rev,"error":err})
            }
        }
    }
    fn dispatch(&mut self, m: &str, p: &V) -> Result<V> {
        match m {
            "snapshot" => return self.snapshot(),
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
                if self.sleeping
                    || self.maintenance
                    || self.stopping
                    || self.connection_busy()
                    || !self.ephemeral.is_null()
                    || self
                        .db
                        .exists("SELECT 1 FROM requests WHERE status='started' LIMIT 1", [])?
                {
                    return fail("conflict", "仍有活动正在进行，请稍后再安装更新。");
                }
                self.maintenance = true;
                self.inbox_cancel();
                return Ok(json!({"ready":true}));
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
                    if m == "tasks.local" || m == "tasks.create" {
                        snapshot["taskChange"] = v;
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
