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
                || store.skip_reply_lookup(s(&child["messageId"]))?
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
        // Feishu cannot filter a single-message lookup by time. Discard any
        // result outside the same local history and grant before it is stored.
        let mut since = history
            .saturating_mul(1000)
            .max(retention::cutoff(service.now()));
        if yes(&self.grant["automatic"]) {
            since = since.max(n(&self.grant["approvedAtMs"]).saturating_add(1));
        }
        Ok(verified_quote(&r, child, since))
    }
}

pub(super) fn verified_quote(r: &V, child: &V, since: i64) -> Option<V> {
    let m = &r["data"]["message"];
    let id = quotes::parent(child)?;
    (yes(&r["ok"])
        && r["identity"] == "user"
        && store::validate_message(m, s(&child["chatId"])).is_ok()
        && m["messageId"] == id
        && crate::topic::same(m, child)
        && !yes(&m["bodyDeleted"])
        && integer(&m["createTimeMs"], since, n(&child["createTimeMs"])))
    .then(|| m.clone())
}
