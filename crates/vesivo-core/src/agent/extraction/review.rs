//! One upgrade pass for old automatic tasks whose quoted follow-up may
//! already have been consumed as an independent topic.
use super::*;

impl Service {
    // Runs in the startup transaction, before identity restoration. Persist
    // references only. Do not open a message store or infer at this stage.
    pub(super) fn queue_quote_reviews(&self, account: &str, cfg: &V) -> Result<()> {
        // Freeze this exclusion before the scheduler consumes any overdue
        // batches. A normal request, even one that fails, must never be retried
        // by the upgrade pass.
        let mut pending = HashMap::<String, Vec<V>>::new();
        for batch in self.a_rows(
            "SELECT value FROM agent_settings WHERE key GLOB ?",
            [format!("taskBatch:{account}:*")],
        )? {
            pending
                .entry(s(&batch["policy"]["chatId"]).to_owned())
                .or_default()
                .extend(
                    items(&batch["sources"])
                        .iter()
                        .map(|entry| entry["id"].clone()),
                );
        }
        for t in self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=?
             AND status='waiting_information' AND business_key GLOB 'local:*'",
            [account],
        )? {
            if !automatic(&t, &cfg["generation"]) || !chat_id(&t["chatId"]) {
                continue;
            }
            let chat = s(&t["chatId"]);
            let p = self.policy(account, chat)?;
            if !yes(&p["inherited"])
                || !extraction_allowed(&p, self.now())
                || !matches_policy(cfg, &p)
            {
                continue;
            }
            self.aset(
                &format!("taskBatch:{account}:{chat}:review:{}", s(&t["taskId"])),
                &json!({"generation":cfg["generation"], "policy":marker(&p), "due":self.now(),
                    "reviewOnly":true, "reviewTask":t["taskId"], "version":digest(&t),
                    "pending":pending.get(chat)}),
            )?;
        }
        Ok(())
    }

    // Called only inside the normal extraction boundary. Use the latest
    // direct owner quote, and defer to ordinary ingestion for new replies.
    pub(super) fn quote_review(
        &self,
        batch: &V,
        local: &[V],
        history: &[V],
        owner: &V,
        echoes: &HashSet<String>,
    ) -> Option<V> {
        let t = local.iter().find(|t| {
            t["taskId"] == batch["reviewTask"]
                && automatic(t, &batch["generation"])
                && batch["version"] == digest(t)
        })?;
        let m = history
            .iter()
            .filter(|m| resolution::linked(t, m) && owner_spoke(m, owner, echoes, self.now()))
            .max_by_key(|m| n(&m["createTimeMs"]))?;
        let id = &m["messageId"];
        if !(1..n(&batch["due"])).contains(&n(&m["firstSeenMs"])) || has(&batch["pending"], id) {
            return None;
        }
        let mut review = batch.clone();
        review["thread"] = topic_key(m);
        review["sources"] = json!([{"id":id,"at":m["createTimeMs"],"hash":text_hash(&m["text"])}]);
        Some(review)
    }
}
