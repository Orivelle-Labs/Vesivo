//! Message operations persist a one-use authorization and a platform UUID.
//! Parent lookup, dispatch, and readback are distinct phases. Only "prepared"
//! can perform a write, including when an accepted envelope lost its body.
use super::*;

fn timestamp(v: &V) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s(v))
        .ok()
        .map(|date| date.timestamp_millis())
}

pub(super) fn authorized(op: &V, key: &str, now: i64, delegation: Option<&V>) -> bool {
    let auth = &op["authorization"];
    let rule = auth["delegationType"] == "automatic_reply"
        && required(&auth["replyRuleId"])
        && required(&op["parentMessageId"])
        && required(&auth["expiresAt"]);
    // A scheduled check need not quote a peer. It must instead point to
    // a verified owner-confirmed send and a fresh, exact follow-up grant.
    let follow = auth["delegationType"] == "automatic_follow_up"
        && required(&auth["replyRuleId"])
        && fingerprint(&auth["followUpBinding"])
        && required(&auth["ownerOperationId"])
        && auth["ownerOperationId"] != op["operationId"]
        && required(&auth["expiresAt"]);
    let delegated = auth["approvedBy"] == "policy"
        && auth["source"] == "policy_delegation"
        && (auth["delegationType"] == "owner_exception" || rule || follow)
        && required(&auth["policyId"])
        && integer(&auth["policyVersion"], 0, i64::MAX)
        && fingerprint(&auth["parametersSha256"])
        && delegation.is_some_and(|expected| {
            [
                "delegationType",
                "replyRuleId",
                "followUpBinding",
                "ownerOperationId",
                "policyId",
                "policyVersion",
                "approvalId",
                "parametersSha256",
            ]
            .iter()
            .all(|field| auth[*field] == expected[*field])
        });
    let exact =
        delegation.is_none() && auth["approvedBy"] == "user" && auth["source"] == "user_config";
    !yes(&op["bodyDeleted"])
        && required(&op["operationId"])
        && required(&op["chatId"])
        && !s(&op["text"]).is_empty()
        && (op["parentMessageId"].is_null() || required(&op["parentMessageId"]))
        && required(&auth["approvalId"])
        && (exact || delegated)
        && auth["identity"] == "user"
        && auth["accountKey"] == key
        && auth["chatId"] == op["chatId"]
        && auth["text"] == op["text"]
        && auth["parentMessageId"] == op["parentMessageId"]
        && topic::same(auth, op)
        && (op["threadId"].is_null()
            || topic::valid(&op["threadId"]) && platform_id(&op["parentMessageId"], "om_"))
        && auth["maxUses"] == 1
        && timestamp(&auth["approvedAt"]).is_some_and(|t| t <= now)
        && auth
            .get("expiresAt")
            .is_none_or(|v| timestamp(v).is_some_and(|t| t > now))
}

pub(super) fn message_command(op: &V, dry_run: bool) -> (&'static str, V) {
    let mut p = json!({"text":op["text"],"uuid":op["uuid"],"dryRun":dry_run});
    if op["parentMessageId"].is_null() {
        p["chatId"] = op["chatId"].clone();
        ("sendText", p)
    } else {
        p["messageId"] = op["parentMessageId"].clone();
        let threaded = !op["threadId"].is_null();
        p["replyInThread"] = json!(threaded);
        if threaded {
            p["threadId"] = op["threadId"].clone();
        }
        ("replyText", p)
    }
}

impl Store {
    pub(super) fn operation(&self, id: &str) -> Result<Option<V>> {
        let mut statement=self.db.prepare("SELECT operation_json,uuid,status,platform_message_id,last_result_json,created_at_ms,updated_at_ms FROM operations WHERE account_key=? AND operation_id=?")?;
        let mut rows = statement.query(params![self.key, id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let mut v = parse(&row.get::<_, String>(0)?)?;
        if v["operationId"] != id {
            return Err(safe_error("storage"));
        }
        v["uuid"] = json!(row.get::<_, String>(1)?);
        v["status"] = json!(row.get::<_, String>(2)?);
        v["platformMessageId"] = json!(row.get::<_, Option<String>>(3)?);
        v["lastResult"] = row
            .get::<_, Option<String>>(4)?
            .as_deref()
            .map(parse)
            .transpose()?
            .unwrap_or(V::Null);
        v["createdAtMs"] = json!(row.get::<_, i64>(5)?);
        v["updatedAtMs"] = json!(row.get::<_, i64>(6)?);
        Ok(Some(v))
    }
    pub(super) fn prepare_send(&self, op: &V, uuid: &str, now: i64) -> Result<V> {
        let id = s(&op["operationId"]);
        if let Some(existing) = self.operation(id)? {
            if [
                "chatId",
                "text",
                "parentMessageId",
                "threadId",
                "threadRootId",
                "authorization",
            ]
            .iter()
            .any(|name| existing[*name] != op[*name])
            {
                return fail("conflict", "发送操作已经绑定其他参数或许可。");
            }
            return Ok(existing);
        }
        if self.chat(s(&op["chatId"]))?.is_none() {
            return fail("permission", "只能在已选择的原始会话中发送。");
        }
        self.db.execute(
            "INSERT INTO operations VALUES (?,?,?,?,?,'prepared',NULL,NULL,?,?)",
            params![
                self.key,
                id,
                s(&op["authorization"]["approvalId"]),
                op.to_string(),
                uuid,
                now,
                now
            ],
        )?;
        self.operation(id)?.ok_or_else(|| safe_error("storage"))
    }
    pub(super) fn claim_send(&self, op: &V, now: i64) -> Result<()> {
        if self.db.execute("UPDATE operations SET status='sending',updated_at_ms=? WHERE account_key=? AND operation_id=? AND uuid=? AND status='prepared'",
            params![now,self.key,s(&op["operationId"]),s(&op["uuid"])])?!=1 {
            return fail("conflict","已提交的操作不能再次发送。");
        }
        Ok(())
    }
    pub(super) fn finish_send(
        &self,
        op: &V,
        status: &str,
        receipt: Option<&str>,
        result: &V,
        now: i64,
    ) -> Result<V> {
        if !matches!(status, "unknown" | "verified" | "rejected" | "accepted") {
            return Err(safe_error("validation"));
        }
        let id = s(&op["operationId"]);
        let from = if status == "verified" {
            s(&op["status"])
        } else {
            "sending"
        };
        if status == "verified" && !matches!(from, "verified" | "unknown" | "accepted") {
            return Err(safe_error("permission"));
        }
        if self.db.execute("UPDATE operations SET status=?,platform_message_id=COALESCE(?,platform_message_id),last_result_json=?,updated_at_ms=? WHERE account_key=? AND operation_id=? AND uuid=? AND status=?",
            params![status,receipt,result.to_string(),now,self.key,id,s(&op["uuid"]),from])?!=1{return Err(safe_error("conflict"));}
        self.operation(id)?.ok_or_else(|| safe_error("storage"))
    }
    pub(super) fn send_receipt(&self, op: &V, r: &V, now: i64) -> Result<V> {
        let message_id = &r["data"]["message"]["messageId"];
        if yes(&r["ok"]) && r["identity"] == "user" && required(message_id) {
            return self.finish_send(
                op,
                "accepted",
                message_id.as_str(),
                &json!({"ok":true,"kind":"success","level":"platform_accepted"}),
                now,
            );
        }
        // An error string or nested diagnostic is never a receipt. Only an
        // allowlisted platform id from normalization may survive a failure.
        let receipt = (!yes(&r["ok"]) && platform_id(&r["platformMessageId"], "om_"))
            .then(|| s(&r["platformMessageId"]));
        let kind = if yes(&r["ok"]) {
            "protocol"
        } else {
            r["kind"].as_str().unwrap_or("protocol")
        };
        let unknown = receipt.is_some()
            || yes(&r["resultUnknown"])
            || matches!(kind, "network" | "process" | "protocol" | "unknown");
        let mut result = json!({"ok":false,"kind":kind,"resultUnknown":unknown});
        if !yes(&r["ok"]) {
            result["code"] = r["code"].clone();
        }
        self.finish_send(
            op,
            if unknown { "unknown" } else { "rejected" },
            receipt,
            &result,
            now,
        )
    }
}

fn tool_receipt(op: &V, verified: bool, accepted: bool, kind: &str) -> V {
    let status = if verified {
        "verified"
    } else if accepted {
        "accepted"
    } else {
        "unknown"
    };
    json!({"ok":verified,"kind":if verified{"success"}else{kind},"status":status,
        "data":{"operationId":op["operationId"],"platformMessageId":op["platformMessageId"],"status":if verified{"verified"}else{s(&op["status"])}},
        "evidence":{"operationId":op["operationId"],"platformMessageId":op["platformMessageId"],"chatId":op["chatId"],"parentMessageId":op["parentMessageId"],
            "level":if verified{"platform_readback"}else{"unverified"}}})
}

impl Service {
    // The sent operation preserves the original one-shot delegation even
    // when verification succeeds later and the UI approval has expired.
    pub(crate) fn verified_owner_reply(&self, op: &V, mid: &V) -> Result<bool> {
        let Some(sent) = self.current_store()?.operation(s(&op["operationId"]))? else {
            return Ok(false);
        };
        let grant = &sent["authorization"];
        Ok(sent["status"] == "verified"
            && sent["platformMessageId"] == *mid
            && sent["chatId"] == op["chatId"]
            && sent["text"] == op["arguments"]["text"]
            && sent["parentMessageId"] == op["arguments"]["parentMessageId"]
            && topic::same(&sent, &op["arguments"])
            && grant["delegationType"] == "owner_exception"
            && grant["accountKey"] == op["accountKey"]
            && grant["chatId"] == op["chatId"]
            && grant["policyId"] == op["policyId"]
            && grant["policyVersion"] == op["policyVersion"]
            && grant["parametersSha256"] == op["digest"])
    }

    pub(crate) fn uncertain_message_id(&self, id: &str, chat: &str) -> Result<Option<V>> {
        Ok(self
            .current_store()?
            .operation(id)?
            .filter(|op| op["chatId"] == chat && stable_id(&op["platformMessageId"]))
            .map(|op| op["platformMessageId"].clone()))
    }

    pub(crate) fn message_tool(&mut self, name: &str, args: &V, ctx: &V) -> Result<V> {
        if name == "messages_reconcile" {
            self.check_tool(ctx, None, &["im:message"])?;
            let id = args["operationId"]
                .as_str()
                .unwrap_or_else(|| s(&ctx["operationId"]));
            let Some(op) = self.current_store()?.operation(id)? else {
                return Err(safe_error("permission"));
            };
            if op["chatId"] != ctx["task"]["chatId"] {
                return Err(safe_error("permission"));
            }
            let result = self.verify_message(&op, None, false)?;
            self.check_tool(ctx, None, &["im:message"])?;
            return Ok(result);
        }
        if name != "messages_reply" {
            return Err(safe_error("unsupported"));
        }
        let key = self.active_key()?;
        let id = s(&ctx["operationId"]);
        let result = self.reply_message(args, ctx);
        if let Err(ref error) = result {
            let op = if let Some(store) = self.inbox.stores.get(&key) {
                store.operation(id)?
            } else {
                None
            };
            if op.as_ref().is_none_or(|op| op["status"] == "prepared") {
                return Ok(json!({"ok":false,"kind":error.kind,"notDispatched":true}));
            }
        }
        result
    }

    fn verify_send_permission(&self, op: &V, args: &V, ctx: &V) -> Result<()> {
        self.check_reply(args, ctx)?;
        let key = self.active_key()?;
        if self.cancelled()
            || ctx["task"]["accountKey"] != key
            || op["operationId"] != ctx["operationId"]
            || ["chatId", "text", "parentMessageId", "threadId"]
                .iter()
                .any(|field| op[*field] != args[*field])
            || !authorized(op, &key, self.now(), Some(&ctx["authorization"]))
            || ctx["authorization"]["parametersSha256"]
                != digest(&json!({"toolName":"messages_reply","arguments":args}))
            || ctx["authorization"]["policyId"] != ctx["policy"]["policyId"]
            || ctx["authorization"]["policyVersion"] != ctx["policy"]["version"]
        {
            return Err(safe_error("permission"));
        }
        Ok(())
    }
    fn reply_message(&mut self, args: &V, ctx: &V) -> Result<V> {
        self.check_reply(args, ctx)?;
        let key = self.active_key()?;
        let id = s(&ctx["operationId"]);
        let existing = self.current_store()?.operation(id)?;
        let preparing = existing.is_none();
        let mut op = existing.unwrap_or_else(|| {
            let mut op = json!({"operationId":id,"chatId":args["chatId"],"text":args["text"],
                "parentMessageId":args["parentMessageId"],"authorization":ctx["authorization"]});
            if let Some(thread) = args.get("threadId") {
                op["threadId"] = thread.clone();
            }
            op
        });
        if op["chatId"] != args["chatId"]
            || !topic::same(&op, args)
            || !topic::same(args, &ctx["task"])
            || ctx["task"]["accountKey"] != key
        {
            return Err(safe_error("permission"));
        }
        if preparing || op["status"] == "prepared" {
            self.verify_send_permission(&op, args, ctx)?;
            for source in self.dispatch_sources(ctx)? {
                let parent =
                    self.feishu("getMessage", &json!({"messageId":source["messageId"]}))?;
                if !yes(&parent["ok"]) {
                    return Err(safe_error(parent["kind"].as_str().unwrap_or("protocol")));
                }
                if parent["identity"] != "user" {
                    return Err(safe_error("permission"));
                }
                let fresh = &parent["data"]["message"];
                if !topic::same(&op, &source)
                    || !topic::same(&source, fresh)
                    || !op["threadId"].is_null() && source["rootId"] != fresh["rootId"]
                {
                    return Ok(
                        json!({"ok":false,"kind":"conflict","notDispatched":true,"sourceChanged":true}),
                    );
                }
                if !op["threadId"].is_null() && source["messageId"] == op["parentMessageId"] {
                    // The request addresses the reviewed message. Feishu can
                    // flatten the response's parent_id to the thread root.
                    let root = fresh
                        .get("rootId")
                        .filter(|id| !id.is_null() && *id != "")
                        .unwrap_or(&fresh["messageId"]);
                    if !platform_id(root, "om_") || !preparing && op["threadRootId"] != *root {
                        return Err(safe_error("permission"));
                    }
                    op["threadRootId"] = root.clone();
                }
                // Revalidate after each read, including the final one.
                self.verify_send_permission(&op, args, ctx)?;
                if self.current_store()?.refresh_reply_source(&source, fresh)? {
                    return Ok(
                        json!({"ok":false,"kind":"conflict","notDispatched":true,"sourceChanged":true}),
                    );
                }
            }
            if !op["threadId"].is_null() && !platform_id(&op["threadRootId"], "om_") {
                return Err(safe_error("permission"));
            }
            if !self.recheck_cloud_send(ctx)? {
                return Ok(
                    json!({"ok":false,"kind":"conflict","notDispatched":true,"sourceChanged":true}),
                );
            }
            // Bind the one-use permission only after the originals match.
            if preparing {
                // A selected destination can be confirmed before the first
                // collection window. Register only the already authorized
                // baseline, leaving the reading cursor and history untouched.
                let chat = s(&op["chatId"]);
                if ctx["task"]["delegationDelivery"].is_object()
                    && op["parentMessageId"].is_null()
                    && ctx["authorization"]["delegationType"] == "owner_exception"
                    && self.current_store()?.chat(chat)?.is_none()
                {
                    let grant = self.grant_for(s(&ctx["policy"]["readGrantId"]), chat)?;
                    let view = self
                        .chats()?
                        .into_iter()
                        .find(|c| c["chatId"] == chat)
                        .ok_or_else(|| safe_error("permission"))?;
                    self.current_store()?.select_chat(
                        chat,
                        s(&view["chatType"]),
                        n(&grant["earliestReadSec"]),
                    )?;
                }
                op = self
                    .current_store()?
                    .prepare_send(&op, &self.id(), self.now())?;
            }
            self.verify_send_permission(&op, args, ctx)?;
            self.current_store()?.claim_send(&op, self.now())?;
            let (command, params) = message_command(&op, false);
            let r = self
                .feishu(command, &params)
                .unwrap_or_else(|_| json!({"ok":false,"kind":"process","resultUnknown":true}));
            op = self
                .inbox
                .stores
                .get(&key)
                .ok_or_else(|| safe_error("storage"))?
                .send_receipt(&op, &r, self.now())?;
            if op["status"] != "accepted" {
                return Ok(
                    json!({"ok":false,"kind":op["lastResult"]["kind"],"resultUnknown":op["status"]=="unknown","status":op["status"],
                    "data":{"operationId":id,"platformMessageId":op["platformMessageId"],"status":op["status"]}}),
                );
            }
        }
        if !matches!(s(&op["status"]), "accepted" | "unknown" | "verified") {
            return Ok(json!({"ok":false,"kind":"unknown"}));
        }
        self.check_reply(args, ctx)?;
        self.verify_message(&op, None, true)
    }

    // No product IPC accepts a candidate id. An owner-associated candidate
    // is an internal reconciliation option and cannot override a known id.
    pub(super) fn verify_message(
        &mut self,
        op: &V,
        candidate: Option<(&str, bool)>,
        from_send: bool,
    ) -> Result<V> {
        if !matches!(s(&op["status"]), "accepted" | "unknown" | "verified") {
            return Err(safe_error("validation"));
        }
        let failure =
            |kind: &str| tool_receipt(op, false, from_send && op["status"] == "accepted", kind);
        let stored = op["platformMessageId"]
            .as_str()
            .filter(|id| !id.trim().is_empty());
        let id = match (stored, candidate) {
            (Some(id), Some((other, _))) if id != other => return Err(safe_error("validation")),
            (Some(id), _) => id,
            (None, Some((id, true))) if !id.trim().is_empty() => id,
            _ => return Ok(failure("unknown")),
        };
        let key = self.active_key()?;
        let r = match self.feishu("getMessage", &json!({"messageId":id})) {
            Ok(v) => v,
            Err(_) => return Ok(failure("network")),
        };
        if !yes(&r["ok"]) {
            return Ok(failure(r["kind"].as_str().unwrap_or("protocol")));
        }
        let store = self
            .inbox
            .stores
            .get(&key)
            .ok_or_else(|| safe_error("storage"))?;
        let m = &r["data"]["message"];
        if r["identity"] != "user"
            || m["messageId"] != id
            || m["sender"]["type"] != "user"
            || m["sender"]["id"] != store.owner
            || yes(&m["deleted"])
            || !m["text"].is_string()
            || yes(&m["bodyDeleted"])
            || !store::matches_message(op, m)
        {
            return Ok(failure("protocol"));
        }
        let saved=store.finish_send(op,"verified",Some(id),&json!({"ok":true,"kind":"success","level":"platform_readback","candidateAssociatedByUser":stored.is_none()}),self.now())?;
        Ok(tool_receipt(&saved, true, false, "success"))
    }
}
