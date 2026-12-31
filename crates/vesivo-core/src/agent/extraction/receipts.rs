//! An agent echo alone is never an owner statement. Use the same verified,
//! per-message approval for a new commitment and its subsequent resolution.
use super::*;

impl Service {
    pub(super) fn approved_statement(
        &self,
        p: &V,
        id: &V,
        op_id: &str,
        stored: Option<&V>,
        since: i64,
    ) -> Result<Option<V>> {
        let op = self.agent_operation(op_id)?;
        let r = &op["result"];
        let mid = r["data"]
            .get("platformMessageId")
            .unwrap_or(&r["evidence"]["platformMessageId"]);
        if op["accountKey"] != p["accountKey"]
            || op["chatId"] != p["chatId"]
            || op["status"] != "verified"
            || op["toolName"] != "messages_reply"
            || mid != id
            || op["policyId"] != p["policyId"]
            || op["policyVersion"] != p["version"]
            || n(&op["createdAtMs"]) <= since
            || n(&op["createdAtMs"]) > self.now()
            || !self.verified_owner_reply(&op, mid)?
            || stored.is_some_and(|m| {
                m["source"] != "agent_echo"
                    || !topic::same(m, &op["arguments"])
                    || yes(&m["deleted"])
                    || yes(&m["bodyDeleted"])
                    || yes(&m["baseline"])
                    || no_marker(&m["text"]) != no_marker(&op["arguments"]["text"])
            })
        {
            return Ok(None);
        }
        Ok(Some(
            json!({"messageId":id, "source":"owner_approved", "text":no_marker(&op["arguments"]["text"]),
            "createTimeMs":op["createdAtMs"],"parentId":op["arguments"]["parentMessageId"],"threadId":op["arguments"]["threadId"]}),
        ))
    }

    // Resolve specific references only. Even a matching receipt is never
    // eligible as a new candidate or general conversation context.
    pub(super) fn prior_statements(
        &self,
        batch: &V,
        local: &[V],
        candidates: &[V],
        history: &[V],
        since: i64,
    ) -> Result<Vec<V>> {
        let mut ids: HashSet<_> = local
            .iter()
            .filter(|t| {
                t["taskId"] == batch["progressTask"] && stable_id(&batch["progressTask"])
                    || automatic(t, &batch["generation"])
                        && candidates.iter().any(|m| resolution::matches_item(t, m))
            })
            .flat_map(|t| items(&t["source"]["messageIds"]))
            .map(s)
            .collect();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        for m in history {
            if m["source"] != "agent_echo" {
                ids.remove(s(&m["messageId"]));
            }
        }
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let p = &batch["policy"];
        let mut query = self.db.prepare(
            "SELECT operation_id,
            coalesce(json_extract(result_json,'$.data.platformMessageId'),
                     json_extract(result_json,'$.evidence.platformMessageId')) AS mid
            FROM agent_operations WHERE account_key=? AND chat_id=? AND status='verified'
            AND tool_name='messages_reply' AND mid IN (SELECT value FROM json_each(?))",
        )?;
        let mut rows = query.query(params![
            s(&p["accountKey"]),
            s(&p["chatId"]),
            json!(ids).to_string()
        ])?;
        let mut approved = vec![];
        while let Some(row) = rows.next()? {
            let id = json!(row.get::<_, String>(1)?);
            let stored = history.iter().find(|m| m["messageId"] == id);
            if let Some(m) =
                self.approved_statement(p, &id, &row.get::<_, String>(0)?, stored, since)?
                && candidates
                    .iter()
                    .all(|candidate| topic::same(&m, candidate))
            {
                approved.push(m);
            }
        }
        Ok(approved)
    }
}
