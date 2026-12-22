//! Image resources use the remaining request allowance of the most recent
//! authorized read, or a new, normally metered window. Never advance cursors.
use super::*;

const READ_FAILED: &str = "未能读取这轮消息的图片。请核对原图和飞书读取权限后重新起草。";
const LIMITED: &str = "图片读取额度不足，请稍后重新起草或在飞书查看原图。";
const NO_CONTENT: &str = "图片已失效、过大或格式不支持。请在飞书查看原图，本轮未生成回复。";

impl Service {
    pub(crate) fn model_images(&mut self, task: &V, policy: &V) -> Result<Vec<V>> {
        let sources = items(&task["imageSources"]);
        if sources.is_empty() {
            return Ok(vec![]);
        }
        if sources.len() > vision::MAX_IMAGES {
            return fail(
                "unsupported",
                "一轮最多分析 4 张图片，请分开发送或由本人核对。",
            );
        }
        if !task["learning"].is_null() || !task["review"].is_null() || self.inbox.reading {
            return Err(safe_error("permission"));
        }
        self.agent_base(task, Some(policy), false)?;
        let chat = s(&task["chatId"]);
        let grant = self.grant_for(s(&policy["readGrantId"]), chat)?;
        let c = self
            .chats()?
            .into_iter()
            .find(|c| c["chatId"] == chat)
            .ok_or_else(|| safe_error("permission"))?;
        let start = self.local_read_start_ms(&c, &grant)?;
        let records = self.list_messages(chat, Some(&task["imageSources"]))?;
        let mut keys = vec![];
        let mut checked = HashSet::new();
        for mid in sources {
            if !checked.insert(s(mid)) {
                continue;
            }
            let m = records
                .iter()
                .find(|m| m["messageId"] == *mid)
                .ok_or_else(|| Error::new("permission", READ_FAILED))?;
            if !platform_id(mid, "om_")
                || !stable_id(mid)
                || !items(&task["contextMessageIds"]).contains(mid)
                || m["chatId"] != chat
                || m["source"] != "peer"
                || m["sender"]["type"] != "user"
                || !yes(&m["eligibleForReply"])
                || yes(&m["baseline"])
                || yes(&m["deleted"])
                || yes(&m["bodyDeleted"])
                || !vision::visual(m)
                || !integer(&m["createTimeMs"], start, self.now())
                || n(&m["firstSeenMs"]) < n(&policy["activatedAtMs"])
            {
                return fail("permission", READ_FAILED);
            }
            let attached = items(&m["imageKeys"]);
            if attached.is_empty()
                || m["msgType"] == "image" && attached.len() != 1
                || attached.iter().any(|k| !vision::key(s(k)))
            {
                return fail("unsupported", NO_CONTENT);
            }
            for key in attached {
                keys.push((mid, key));
            }
        }
        if !keys.iter().map(|(id, _)| *id).eq(sources.iter()) {
            return fail("permission", READ_FAILED);
        }
        if keys.len() as i64 > n(&grant["maxRequestsPerWindow"]) {
            return fail("permission", LIMITED);
        }
        self.assert_current_binding()?;
        let mut window = Window {
            grant,
            account: self.active_key()?,
            epoch: self.epoch,
            id: self.id(),
            chat,
            requests: 0,
            received: 0,
            inserted: false,
        };
        window.allowed(self)?;
        let last=self.db.query_row(
            "SELECT run_id,requests,status FROM runs WHERE grant_id=? AND chat_id=? AND account_key=? ORDER BY started_ms DESC,rowid DESC LIMIT 1",
            params![window.grant_id(),chat,window.account],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?))
        ).optional()?;
        let reuse = if let Some((id, requests, status)) = last
            && status == "complete"
            && requests >= 0
            && requests + keys.len() as i64 <= n(&window.grant["maxRequestsPerWindow"])
        {
            window.id = id;
            window.requests = requests;
            true
        } else {
            window.reserve(self).map_err(|e| {
                if e.kind == "permission" {
                    Error::new("permission", LIMITED)
                } else {
                    e
                }
            })?;
            false
        };
        let result = (|| {
            let mut images = Vec::with_capacity(keys.len());
            for (mid, key) in keys {
                // A previous resource may have taken long enough for the
                // task deadline, cancellation or policy expiry to kick in.
                self.agent_base(task, Some(policy), false)?;
                window.charge_request(self, if reuse { "complete" } else { "running" })?;
                let mut r =
                    self.feishu("messageImage", &json!({"messageId":mid,"imageKey":key}))?;
                window.allowed(self)?;
                if !yes(&r["ok"]) {
                    let kind = s(&r["kind"]);
                    return fail(
                        kind,
                        if kind == "unsupported" {
                            NO_CONTENT
                        } else {
                            READ_FAILED
                        },
                    );
                }
                if r["identity"] != "user" {
                    return fail("permission", READ_FAILED);
                }
                let data = &mut r["data"];
                if data["messageId"] != *mid || !vision::jpeg(s(&data["jpeg"])) {
                    return fail("protocol", NO_CONTENT);
                }
                images.push(json!({"messageId":mid,"jpeg":data["jpeg"].take()}));
            }
            Ok(images)
        })();
        if !reuse {
            self.db.execute("UPDATE runs SET status=?,completed_ms=?,error_kind=? WHERE run_id=? AND status='running'",
                params![if result.is_ok(){"complete"}else{"failed"},self.now(),result.as_ref().err().map(|e|&e.kind),window.id])?;
        }
        result
    }
}
