//! Image resources use the remaining request allowance of the most recent
//! authorized read, or a new, normally metered window. Never advance cursors.
use super::*;
use crate::diagnostics::{Code, ImageFailure, Operation, Stage, Trace};

const READ_FAILED: &str = "未能读取这轮消息的图片。请核对原图和飞书读取权限。";

fn rejected(service: &Service, trace: Trace, failure: ImageFailure) -> Error {
    use ImageFailure::*;
    let (kind, code) = if failure == Receipt {
        ("protocol", Code::Protocol)
    } else {
        ("unsupported", Code::Unsupported)
    };
    service.report_image_failure(trace, failure, code);
    Error::new(
        kind,
        match failure {
            Key => "消息缺少图片信息，请在飞书查看原图。",
            Format => "暂不支持这种图片格式，请在飞书查看原图。",
            Frames => "暂不支持多帧图片，请在飞书查看原图。",
            Dimensions => "图片尺寸过大，请在飞书查看原图。",
            EncodeSize => "图片压缩后仍然过大，请在飞书查看原图。",
            Decode => "未能打开图片，请在飞书查看原图。",
            Receipt => "未能核对这条消息的图片，请稍后重试。",
        },
    )
}

impl Service {
    // The stored text may remain available after collection is paused.
    // A new resource read and its resulting model answer both need a live grant.
    pub(crate) fn learning_image_grant(&self, task: &V, policy: &V) -> Result<V> {
        let grant = self.grant_for(s(&policy["readGrantId"]), s(&task["chatId"]))?;
        if yes(&grant["collectionPaused"])
            || task["learning"]["grantId"] != grant["grantId"]
            || items(&task["imageSources"]).len() > n(&grant["maxRequestsPerWindow"]) as usize
        {
            return fail("permission", "当前图片读取许可已暂停、变更或超过单轮额度。");
        }
        Ok(grant)
    }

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
        if !task["review"].is_null() || self.inbox.reading {
            return Err(safe_error("permission"));
        }
        self.agent_base(task, Some(policy), false)?;
        let learning = !task["learning"].is_null();
        if learning {
            self.check_learning_images(task, policy)?;
        }
        let chat = s(&task["chatId"]);
        let grant = if learning {
            self.learning_image_grant(task, policy)?
        } else {
            self.grant_for(s(&policy["readGrantId"]), chat)?
        };
        let c = self
            .chats()?
            .into_iter()
            .find(|c| c["chatId"] == chat)
            .ok_or_else(|| safe_error("permission"))?;
        let start = self.local_read_start_ms(&c, &grant)?;
        let records = self.list_messages(chat, Some(&task["imageSources"]))?;
        let trace = Trace::new(Operation::MessageImage, Stage::ReadImage, slice_start);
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
                || !crate::topic::same(task, m)
                || !learning && m["source"] != "peer"
                || m["sender"]["type"] != "user"
                || !learning && !yes(&m["eligibleForReply"])
                || yes(&m["baseline"])
                || yes(&m["deleted"])
                || yes(&m["bodyDeleted"])
                || !vision::visual(m)
                || !integer(&m["createTimeMs"], start, self.now())
                || !learning && n(&m["firstSeenMs"]) < n(&policy["activatedAtMs"])
            {
                return fail("permission", READ_FAILED);
            }
            let attached = items(&m["imageKeys"]);
            if attached.is_empty()
                || m["msgType"] == "image" && attached.len() != 1
                || attached.iter().any(|k| !vision::key(s(k)))
            {
                return Err(rejected(self, trace, ImageFailure::Key));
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
            task["threadId"],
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
        let mut started = self.now();
        let reuse = if let Some(at) = window.reuse_completed(self)?
            && (!learning || window.requests + sources.len() as i64 <= cap)
        {
            started = at;
            true
        } else {
            if learning && window.requests > 0 {
                // A previous collection may have consumed part of the last
                // window. Do not spend its remainder on a partial summary.
                window.id = self.id();
                window.requests = 0;
            }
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
                if learning && buffer.loaded() > 0 {
                    self.check_learning_images(task, policy)?;
                }
                window.charge_request(self, if reuse { "complete" } else { "running" })?;
                let mut r =
                    self.feishu("messageImage", &json!({"messageId":mid,"imageKey":key}))?;
                window.allowed(self)?;
                if !yes(&r["ok"]) {
                    let kind = s(&r["kind"]);
                    if kind == "unsupported" {
                        let cause = match s(&r["subtype"]) {
                            "image_dimensions" => ImageFailure::Dimensions,
                            "image_encode_size" => ImageFailure::EncodeSize,
                            "image_format" => ImageFailure::Format,
                            "image_frames" => ImageFailure::Frames,
                            _ => ImageFailure::Decode,
                        };
                        return Err(rejected(self, trace, cause));
                    }
                    if kind == "protocol" {
                        return Err(rejected(self, trace, ImageFailure::Receipt));
                    }
                    return fail(kind, READ_FAILED);
                }
                if r["identity"] != "user" {
                    return fail("permission", READ_FAILED);
                }
                let data = &mut r["data"];
                if data["messageId"] != *mid || !vision::jpeg(s(&data["jpeg"])) {
                    return Err(rejected(self, trace, ImageFailure::Receipt));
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
