use super::*;

impl Window<'_> {
    // Finish the page chain first. A missing quote must never displace a
    // regular message, starve pagination, or be retried on each overlap.
    pub(super) fn fetch_quotes(
        &mut self,
        service: &mut Service,
        messages: &[V],
        history: i64,
    ) -> Result<Vec<V>> {
        let mut seen: HashSet<_> = messages.iter().map(|m| s(&m["messageId"])).collect();
        let mut result = Vec::new();
        for child in messages.iter().rev() {
            if self.requests >= n(&self.grant["maxRequestsPerWindow"])
                || self.received >= n(&self.grant["maxMessagesPerWindow"])
            {
                break;
            }
            let Some(id) = quotes::parent(child) else {
                continue;
            };
            let store = service.current_store()?;
            if seen.contains(id)
                || store
                    .stored_message(self.chat, s(&child["messageId"]))?
                    .is_some()
                || store.known_message(id)?
                || n(&child["createTimeMs"]) < retention::cutoff(service.now())
            {
                continue;
            }
            seen.insert(id);
            if let Some(quote) = self.fetch_quote(service, child, history)? {
                result.push(quote);
            }
        }
        Ok(result)
    }

    pub(super) fn fetch_quote(
        &mut self,
        service: &mut Service,
        child: &V,
        history: i64,
    ) -> Result<Option<V>> {
        let id = quotes::parent(child).ok_or_else(|| safe_error("permission"))?;
        self.charge(service)?;
        let reply = service.feishu("getMessage", &json!({"messageId":id}));
        self.allowed(service)?;
        let r = match reply {
            Ok(r) if yes(&r["ok"]) => r,
            Err(err) if matches!(err.kind.as_str(), "process" | "storage") => return Err(err),
            _ => return Ok(None),
        };
        self.received += 1;
        service.db.execute(
            "UPDATE runs SET messages=? WHERE run_id=?",
            params![self.received, self.id],
        )?;
        let m = &r["data"]["message"];
        // Feishu cannot filter a single-message lookup by time. Discard any
        // result outside the same local history and grant before it is stored.
        let since = history
            .saturating_mul(1000)
            .max(retention::cutoff(service.now()));
        if r["identity"] != "user"
            || store::validate_message(m, self.chat).is_err()
            || m["messageId"] != id
            || yes(&m["bodyDeleted"])
            || !integer(&m["createTimeMs"], since, n(&child["createTimeMs"]))
            || yes(&self.grant["automatic"])
                && n(&m["createTimeMs"]) <= n(&self.grant["approvedAtMs"])
        {
            return Ok(None);
        }
        Ok(Some(m.clone()))
    }
}
