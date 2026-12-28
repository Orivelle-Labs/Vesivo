//! A reaction has no platform idempotency key. Only the coordinator can claim
//! an operation for dispatch. Every later check is a read of that same message.
use super::*;

fn emoji(value: &V) -> bool {
    let symbol = s(value);
    (1..=64).contains(&symbol.len())
        && symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn timestamp(value: &V) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s(value))
        .ok()
        .map(|date| date.timestamp_millis())
}

fn owner_approved(ctx: &V, op: &V, now: i64) -> bool {
    let a = &ctx["approval"];
    let auth = &ctx["authorization"];
    let task = &ctx["task"];
    let call = &task["pendingCalls"][0];
    a["status"] == "approved"
        && a["toolName"] == "messages_react"
        && a["arguments"] == op["arguments"]
        && a["digest"] == op["digest"]
        && a["taskId"] == task["taskId"]
        && a["informationVersion"] == task["informationVersion"]
        && a["chatId"] == op["chatId"]
        && a["policyId"] == op["policyId"]
        && a["policyVersion"] == op["policyVersion"]
        && fingerprint(&a["sourceVersion"])
        && stable_id(&a["callId"])
        && a["callId"] == call["id"]
        && call["name"] == "messages_react"
        && call["arguments"] == op["arguments"]
        && items(&task["pendingCalls"]).len() == 1
        && stable_id(&a["approvalId"])
        && a["approvalId"] == auth["approvalId"]
        && ctx["automatic"].is_null()
        && auth["delegationType"] == "owner_exception"
        && auth["replyRuleId"].is_null()
        && auth["approvedBy"] == "policy"
        && auth["source"] == "policy_delegation"
        && auth["identity"] == "user"
        && auth["maxUses"] == 1
        && auth["accountKey"] == op["accountKey"]
        && auth["chatId"] == op["chatId"]
        && auth["parentMessageId"] == op["arguments"]["parentMessageId"]
        && auth["policyId"] == op["policyId"]
        && auth["policyVersion"] == op["policyVersion"]
        && auth["parametersSha256"] == op["digest"]
        && integer(&a["approvedAtMs"], 1, now)
        && timestamp(&auth["approvedAt"]) == a["approvedAtMs"].as_i64()
        && timestamp(&auth["expiresAt"]).is_some_and(|at| now < at && at <= n(&a["expiresAtMs"]))
}

fn receipt(op: &V, status: &str, kind: &str) -> V {
    let verified = status == "verified";
    json!({"ok":verified,"kind":kind,"status":status,"data":{"operationId":op["operationId"],"status":status},
        "evidence":{"operationId":op["operationId"],"chatId":op["chatId"],
            "parentMessageId":op["arguments"]["parentMessageId"],
            "level":if verified{"platform_readback"}else{"unverified"}}})
}

#[derive(Debug, PartialEq)]
enum Dispatch<'a> {
    Accepted(i64),
    Rejected(&'a str),
    Unknown,
}

fn dispatch_result<'a>(op: &V, result: &'a V, now: i64) -> Dispatch<'a> {
    if result.get("resultUnknown").is_some_and(|v| v != false) || yes(&result["meta"]["dryRun"]) {
        return Dispatch::Unknown;
    }
    let kind = s(&result["kind"]);
    if result["ok"] == false
        && matches!(
            kind,
            "permission" | "auth" | "validation" | "business" | "rate_limit"
        )
    {
        return Dispatch::Rejected(kind);
    }
    let data = &result["data"];
    if result["ok"] != true
        || result["identity"] != "user"
        || data["messageId"] != op["arguments"]["parentMessageId"]
        || data["emojiType"] != op["arguments"]["emojiType"]
        || !integer(&data["actionTimeMs"], n(&op["createdAtMs"]), now)
    {
        return Dispatch::Unknown;
    }
    Dispatch::Accepted(n(&data["actionTimeMs"]))
}

fn matches_readback(rows: &V, op: &V, exact: Option<i64>, now: i64) -> bool {
    let Some(rows) = rows.as_array() else {
        return false;
    };
    let mut found = false;
    for row in rows {
        if !emoji(&row["emojiType"]) || !integer(&row["actionTimeMs"], 1, now) {
            return false;
        }
        if row["emojiType"] == op["arguments"]["emojiType"] {
            let at = n(&row["actionTimeMs"]);
            if found || at < n(&op["createdAtMs"]) || exact.is_some_and(|time| at != time) {
                return false;
            }
            found = true;
        }
    }
    found
}

impl Service {
    pub(crate) fn can_react(&self) -> bool {
        self.has_scope(feishu::REACTION_READ)
            && (self.has_scope("im:message") || self.has_scope(feishu::REACTION_WRITE))
    }

    fn reaction_operation(&self, ctx: &V, reconcile: bool) -> Result<V> {
        if reconcile {
            self.check_tool(ctx, None, &[feishu::REACTION_READ])?;
        } else {
            if !self.can_react() {
                return Err(safe_error("permission"));
            }
            self.check_tool(ctx, Some("reply"), &["im:message", feishu::REACTION_WRITE])?;
        }
        let op = self.agent_operation(s(&ctx["operationId"]))?;
        let args = &op["arguments"];
        let task = &ctx["task"];
        let policy = &ctx["policy"];
        let mid = &args["parentMessageId"];
        if !stable_id(&ctx["operationId"])
            || op["operationId"] != ctx["operationId"]
            || op["toolName"] != "messages_react"
            || op["taskId"] != task["taskId"]
            || op["accountKey"] != task["accountKey"]
            || op["chatId"] != task["chatId"]
            || op["policyId"] != policy["policyId"]
            || op["policyVersion"] != policy["version"]
            || !integer(&op["createdAtMs"], 1, self.now())
            || op["digest"] != digest(&json!({"toolName":"messages_react","arguments":args}))
            || args.as_object().is_none_or(|fields| fields.len() != 3)
            || args["chatId"] != op["chatId"]
            || !platform_id(mid, "om_")
            || !stable_id(mid)
            || !emoji(&args["emojiType"])
            || task["source"]["messageIds"] != json!([mid])
        {
            return Err(safe_error("permission"));
        }
        if reconcile {
            let mut query = args.clone();
            query["operationId"] = op["operationId"].clone();
            if ctx["arguments"] != query
                || !matches!(s(&op["status"]), "executing" | "unknown" | "accepted")
            {
                return Err(safe_error("permission"));
            }
        } else if ctx["arguments"] != *args
            || op["status"] != "executing"
            || !owner_approved(ctx, &op, self.now())
        {
            return Err(safe_error("permission"));
        }
        Ok(op)
    }

    fn reaction_source(&self, ctx: &V) -> Result<V> {
        let mut sources = self.dispatch_sources(ctx)?;
        if sources.len() != 1 || sources[0]["messageId"] != ctx["arguments"]["parentMessageId"] {
            return Err(safe_error("conflict"));
        }
        Ok(sources.remove(0))
    }

    // None means that Feishu already shows a response by this owner.
    fn reaction_preflight(&mut self, ctx: &V) -> Result<Option<(V, V)>> {
        let op = self.reaction_operation(ctx, false)?;
        let args = &op["arguments"];
        let mid = &args["parentMessageId"];
        let source = self.reaction_source(ctx)?;
        let parent = self.feishu("getMessage", &json!({"messageId":mid}))?;
        if parent["ok"] != true || parent["identity"] != "user" {
            return Err(safe_error(s(&parent["kind"])));
        }
        self.reaction_operation(ctx, false)?;
        let fresh = &parent["data"]["message"];
        if fresh
            .get("chatId")
            .is_some_and(|chat| chat != &source["chatId"])
        {
            return Err(safe_error("conflict"));
        }
        match self.current_store()?.refresh_reply_source(&source, fresh) {
            Ok(false) => {}
            Err(e) if e.kind != "permission" => return Err(e),
            _ => return Err(safe_error("conflict")),
        }
        let rows = self.read_reply_reactions(
            s(&ctx["policy"]["readGrantId"]),
            s(&op["chatId"]),
            &[s(mid)],
        )?;
        let existing = rows[s(mid)]
            .as_array()
            .ok_or_else(|| safe_error("protocol"))?;
        if !existing.is_empty() {
            if !existing.iter().all(|r| {
                emoji(&r["emojiType"])
                    && integer(&r["actionTimeMs"], n(&source["createTimeMs"]), self.now())
            }) {
                return Err(safe_error("protocol"));
            }
            return Ok(None);
        }
        let owner = self.binding()?["userOpenId"].clone();
        if !platform_id(&owner, "ou_") || !stable_id(&owner) {
            return Err(safe_error("auth"));
        }
        let request = json!({"messageId":mid,"userOpenId":owner,"emojiType":args["emojiType"],"dryRun":false});
        // Reading can change the binding, scope, approval or cancellation state.
        self.reaction_operation(ctx, false)?;
        Ok(Some((op, request)))
    }

    fn verify_reaction(&mut self, op: &V, ctx: &V, exact: Option<i64>) -> Result<bool> {
        let mid = s(&op["arguments"]["parentMessageId"]);
        let rows =
            self.read_reply_reactions(s(&ctx["policy"]["readGrantId"]), s(&op["chatId"]), &[mid])?;
        self.reaction_operation(ctx, ctx["toolName"] == "messages_react_reconcile")?;
        Ok(matches_readback(&rows[mid], op, exact, self.now()))
    }

    pub(crate) fn reaction_tool(&mut self, name: &str, args: &V, ctx: &V) -> Result<V> {
        if ctx["toolName"] != name || ctx["arguments"] != *args {
            return Ok(json!({"ok":false,"kind":"permission","notDispatched":true}));
        }
        if name == "messages_react_reconcile" {
            let op = self.reaction_operation(ctx, true)?;
            self.reaction_source(ctx)?;
            // A later addition of the same emoji is a different action. Only
            // a write with no platform receipt can use the operation window.
            let exact = if op["status"] == "accepted" {
                let at = &op["result"]["data"]["actionTimeMs"];
                if !integer(at, n(&op["createdAtMs"]), self.now()) {
                    return Ok(receipt(&op, "unknown", "unknown"));
                }
                Some(n(at))
            } else {
                None
            };
            return Ok(if self.verify_reaction(&op, ctx, exact)? {
                receipt(&op, "verified", "success")
            } else {
                receipt(&op, "unknown", "unknown")
            });
        }
        if name != "messages_react" {
            return Err(safe_error("unsupported"));
        }
        let (op, request) = match self.reaction_preflight(ctx) {
            Ok(Some(prepared)) => prepared,
            Ok(None) => {
                return Ok(json!({"ok":false,"kind":"conflict","notDispatched":true,
                    "alreadyReacted":true}));
            }
            Err(e) => {
                return Ok(json!({"ok":false,"kind":e.kind,"notDispatched":true,
                    "sourceChanged":e.kind=="conflict"}));
            }
        };
        // No error below this point can return the operation to "prepared".
        let Ok(result) = self.feishu("addMessageReaction", &request) else {
            return Ok(receipt(&op, "unknown", "unknown"));
        };
        Ok(match dispatch_result(&op, &result, self.now()) {
            Dispatch::Rejected(kind) => receipt(&op, "rejected", kind),
            Dispatch::Unknown => receipt(&op, "unknown", "unknown"),
            Dispatch::Accepted(at) => {
                if self.verify_reaction(&op, ctx, Some(at)).unwrap_or(false) {
                    receipt(&op, "verified", "success")
                } else {
                    let mut pending = receipt(&op, "accepted", "unknown");
                    pending["data"]["actionTimeMs"] = json!(at);
                    pending
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_requires_one_exact_unexpired_owner_approval() {
        let args = json!({"chatId":"oc_chat","parentMessageId":"om_peer","emojiType":"OK"});
        let hash = digest(&json!({"toolName":"messages_react","arguments":args}));
        let op = json!({"arguments":args,"digest":hash,"accountKey":"account","chatId":"oc_chat",
            "policyId":"policy","policyVersion":3});
        let ctx = json!({
            "task":{"taskId":"task","informationVersion":7,
                "pendingCalls":[{"id":"call","name":"messages_react","arguments":args}]},
            "approval":{"approvalId":"once","status":"approved","toolName":"messages_react",
                "taskId":"task","informationVersion":7,"callId":"call","policyId":"policy",
                "policyVersion":3,"approvedAtMs":1000,"expiresAtMs":3000,"chatId":"oc_chat",
                "arguments":args,"digest":hash,"sourceVersion":sha256("source")},
            "authorization":{"approvalId":"once","delegationType":"owner_exception","approvedBy":"policy",
                "source":"policy_delegation","identity":"user","maxUses":1,"accountKey":"account",
                "chatId":"oc_chat","parentMessageId":"om_peer","policyId":"policy","policyVersion":3,
                "parametersSha256":hash,"approvedAt":"1970-01-01T00:00:01.000Z","expiresAt":"1970-01-01T00:00:03.000Z"}
        });
        assert!(owner_approved(&ctx, &op, 2000));
        assert!(!owner_approved(&ctx, &op, 3000));
        for (path, value) in [
            ("/authorization/delegationType", json!("automatic_reply")),
            ("/authorization/maxUses", json!(2)),
            ("/authorization/parentMessageId", json!("om_other")),
            ("/authorization/accountKey", json!("another")),
            ("/authorization/parametersSha256", json!(sha256("other"))),
            ("/approval/sourceVersion", V::Null),
            ("/approval/callId", json!("different")),
            ("/approval/arguments/emojiType", json!("OTHER")),
            ("/task/informationVersion", json!(8)),
        ] {
            let mut changed = ctx.clone();
            *changed.pointer_mut(path).unwrap() = value;
            assert!(!owner_approved(&changed, &op, 2000), "{path}");
        }
    }

    #[test]
    fn interrupted_or_malformed_writes_cannot_count_as_receipts_or_explicit_rejections() {
        let op =
            json!({"createdAtMs":1000,"arguments":{"parentMessageId":"om_peer","emojiType":"OK"}});
        let accepted = json!({"ok":true,"identity":"user","data":{"messageId":"om_peer",
            "emojiType":"OK","actionTimeMs":1100}});
        assert_eq!(
            dispatch_result(&op, &accepted, 1200),
            Dispatch::Accepted(1100)
        );
        let denied = json!({"ok":false,"kind":"permission","resultUnknown":false});
        assert_eq!(
            dispatch_result(&op, &denied, 1200),
            Dispatch::Rejected("permission")
        );
        for failure in [
            V::Null,
            json!({"ok":false,"kind":"network"}),
            json!({"ok":false,"kind":"business","resultUnknown":true}),
            json!({"ok":false,"kind":"permission","resultUnknown":"false"}),
            json!({"ok":true,"identity":"user","data":{}}),
            json!({"ok":true,"identity":"user","data":accepted["data"],"meta":{"dryRun":true}}),
            json!({"ok":true,"identity":"bot","data":accepted["data"]}),
        ] {
            assert_eq!(dispatch_result(&op, &failure, 1200), Dispatch::Unknown);
        }
        for (key, value) in [
            ("messageId", json!("om_other")),
            ("emojiType", json!("Other")),
            ("actionTimeMs", json!(999)),
            ("actionTimeMs", json!(1201)),
        ] {
            let mut wrong = accepted.clone();
            wrong["data"][key] = value;
            assert_eq!(dispatch_result(&op, &wrong, 1200), Dispatch::Unknown);
        }
    }

    #[test]
    fn reaction_readback_binds_exact_receipt_or_the_original_operation_for_reconciliation() {
        let op = json!({"operationId":"op","createdAtMs":1000,"chatId":"oc_chat",
            "arguments":{"emojiType":"OK","parentMessageId":"om_peer"}});
        let row = json!({"emojiType":"OK","actionTimeMs":1100});
        let rows = json!([row]);
        assert!(matches_readback(&rows, &op, Some(1100), 1200));
        assert!(matches_readback(&rows, &op, None, 1200));
        assert!(!matches_readback(&rows, &op, Some(1101), 1200));
        for bad in [
            V::Null,
            json!([]),
            json!([row, row]),
            json!([{"emojiType":"OK","actionTimeMs":999}]),
            json!([{"emojiType":"OK","actionTimeMs":1201}]),
            json!([{"emojiType":"ok","actionTimeMs":1100}]),
            json!([{"emojiType":"OK","actionTimeMs":"1100"}]),
        ] {
            assert!(!matches_readback(&bad, &op, None, 1200), "{bad}");
        }
        assert_eq!(
            receipt(&op, "verified", "success"),
            json!({"ok":true,"kind":"success","status":"verified",
                "data":{"operationId":"op","status":"verified"},
                "evidence":{"operationId":"op","chatId":"oc_chat","parentMessageId":"om_peer",
                    "level":"platform_readback"}})
        );
    }
}
