//! Image resources use the remaining request allowance of the most recent
//! authorized read, or a new, normally metered window. Never advance cursors.
use super::*;

const READ_FAILED: &str = "未能读取这轮消息的图片。请核对原图和飞书读取权限。";
const NO_CONTENT: &str = "图片已失效、过大或格式不支持。请在飞书查看原图，本轮未生成回复。";

impl Service {
    // A temporary limit yields a wake time, never a partial model request.
    // Rebuild the ordered resource list on every resume before reusing bytes.
    pub(crate) fn load_image_window(
        &mut self,
        task: &V,
        policy: &V,
        buffer: &mut vision::ImageBuffer,
        limit: usize,
    ) -> Result<Option<i64>> {
        let slice_start = self.now();
        let sources = items(&task["imageSources"]);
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
        let binding = digest(&json!([
            task["accountKey"],
            chat,
            grant["grantId"],
            policy["policyId"],
            policy["version"],
            policy["modelFingerprint"],
            keys
        ]));
        if buffer.binding.get_or_insert_with(|| binding.clone()) != &binding
            || buffer.loaded() > keys.len()
        {
            return fail("permission", READ_FAILED);
        }
        if buffer.loaded() == keys.len() {
            return Ok(None);
        }
        let mut bytes = buffer.bytes();
        if bytes >= limit {
            return Ok(Some(self.now()));
        }
        let cap = n(&grant["maxRequestsPerWindow"]);
        let interval = n(&grant["minIntervalMs"]);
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
            "SELECT run_id,requests,status,started_ms FROM runs WHERE grant_id=? AND chat_id=? AND account_key=? ORDER BY started_ms DESC,rowid DESC LIMIT 1",
            params![window.grant_id(),chat,window.account],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?))
        ).optional()?;
        let mut started = self.now();
        let reuse = if let Some((id, requests, status, at)) = last
            && status == "complete"
            && requests >= 0
            && requests < cap
        {
            window.id = id;
            window.requests = requests;
            started = at;
            true
        } else {
            if let Some((used, last)) = self
                .db
                .query_row(
                    "SELECT windows_used,last_started_ms FROM usage WHERE grant_id=? AND chat_id=?",
                    params![window.grant_id(), chat],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)),
                )
                .optional()?
            {
                if !has_read_window(&window.grant, used) {
                    return fail(
                        "permission",
                        "此会话的读取许可总额度已用完，本轮未生成回复。",
                    );
                }
                if let Some(at) = last
                    && at.saturating_add(interval) > self.now()
                {
                    return Ok(Some(at.saturating_add(interval)));
                }
            }
            false
        };
        self.assert_current_binding()?;
        window.allowed(self)?;
        if !reuse {
            started = self.now();
            window.reserve(self)?;
        }
        let result = (|| {
            for (mid, key) in keys.into_iter().skip(buffer.loaded()) {
                // Each download can take 15 seconds. Yield before the next
                // one would use up a focus job's 65-second time slice.
                if window.requests >= cap || bytes >= limit || self.now() - slice_start >= 30_000 {
                    break;
                }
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
                bytes += vision::part_cost(data);
                buffer.parts.push(data.take());
            }
            Ok(if buffer.loaded() == sources.len() {
                None
            } else if window.requests >= cap {
                Some(started.saturating_add(interval))
            } else {
                Some(self.now())
            })
        })();
        if !reuse {
            self.db.execute("UPDATE runs SET status=?,completed_ms=?,error_kind=? WHERE run_id=? AND status='running'",
                params![if result.is_ok(){"complete"}else{"failed"},self.now(),result.as_ref().err().map(|e|&e.kind),window.id])?;
        }
        match result {
            // A throttled request was charged but did not return an image.
            // Resume from that image, respecting the normal read grant.
            Err(e) if e.kind == "rate_limit" => Ok(Some(self.now().saturating_add(60_000))),
            result => result,
        }
    }
}
