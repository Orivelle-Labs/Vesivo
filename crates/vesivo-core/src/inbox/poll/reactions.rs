//! Reaction pages are independent per message. Never treat a missing page,
//! a repeated token, or a change in counts as evidence of no reaction.
use super::*;

const PAGES: usize = 4;

#[derive(Default)]
struct Pages {
    tokens: HashSet<String>,
    mine: Vec<V>,
    seen: i64,
    total: Option<i64>,
}

enum Page {
    Next(String),
    Done(Vec<V>),
}

impl Pages {
    fn append(&mut self, row: &V) -> Option<Page> {
        // A single complete page has already been checked by the adapter.
        if self.seen == 0
            && let Some(rows) = row.as_array()
        {
            return (rows.len() <= 10).then(|| Page::Done(rows.clone()));
        }
        let rows = row["items"].as_array()?;
        let count = row["count"].as_i64()?;
        if !(1..=10).contains(&count) || rows.len() > count as usize {
            return None;
        }
        if !row["total"].is_null() {
            let total = row["total"].as_i64()?;
            if self.total.is_some_and(|old| old != total) || total > 10 * PAGES as i64 {
                return None;
            }
            self.total = Some(total);
        }
        self.seen += count;
        self.mine.extend_from_slice(rows);
        match row.get("nextPageToken")? {
            V::String(token)
                if self.total.is_none_or(|n| self.seen < n)
                    && (1..=4096).contains(&token.len())
                    && token.bytes().all(|b| b.is_ascii_graphic())
                    && self.tokens.insert(token.clone()) =>
            {
                Some(Page::Next(token.clone()))
            }
            V::Null if !self.tokens.is_empty() && self.total.is_none_or(|n| self.seen == n) => {
                Some(Page::Done(std::mem::take(&mut self.mine)))
            }
            _ => None,
        }
    }
}

impl Service {
    // A bounded metadata lookup, like read status under continuous collection.
    // Finite grants pay for every page from the current read window.
    pub(crate) fn read_reply_reactions(
        &mut self,
        grant: &str,
        chat: &str,
        ids: &[&str],
    ) -> Result<V> {
        if !(1..=20).contains(&ids.len())
            || !self.has_scope(feishu::REACTION_READ)
            || self.now() < self.inbox.reaction_retry_at
        {
            return Ok(V::Null);
        }
        let mut window = Window {
            grant: self.grant_for(grant, chat)?,
            account: self.active_key()?,
            epoch: self.epoch,
            id: String::new(),
            chat,
            requests: 0,
            received: 0,
            inserted: false,
        };
        if !self.inbox.reading {
            self.assert_current_binding()?;
            if !self.has_scope(feishu::REACTION_READ) {
                return Ok(V::Null);
            }
        }
        let finite = !continuous_inbox(&window.grant);
        if finite && window.reuse_completed(self)?.is_none() {
            return Ok(V::Null);
        }
        let owner = self.binding()?["userOpenId"].clone();
        let mut pending = ids.to_vec();
        let mut pages = HashMap::<&str, Pages>::new();
        let mut tokens = json!({});
        let mut complete = json!({});
        for index in 0..PAGES {
            window.allowed(self)?;
            if finite {
                if window.requests >= n(&window.grant["maxRequestsPerWindow"]) {
                    break;
                }
                window.charge_request(self, "complete")?;
            }
            let mut args = json!({"messageIds":pending,"userOpenId":owner});
            if index > 0 {
                args["pageTokens"] = std::mem::replace(&mut tokens, json!({}));
            }
            let result = self.feishu("messageReactions", &args);
            window.allowed(self)?;
            let response = match result {
                Ok(r) if r["ok"] == true && r["identity"] == "user" && r["data"].is_object() => r,
                Ok(r)
                    if r["kind"] == "permission"
                        && items(&r["missingScopes"])
                            .iter()
                            .any(|x| x == feishu::REACTION_READ) =>
                {
                    self.reaction_scope_denied()?;
                    return Ok(V::Null);
                }
                result => {
                    let delay = match result {
                        Ok(r) if r["kind"] == "rate_limit" => n(&r["retryAfterMs"]).max(60_000),
                        _ => 30_000,
                    };
                    self.inbox.reaction_retry_at = self.now().saturating_add(delay);
                    break;
                }
            };
            pending.retain(|&id| {
                match pages.entry(id).or_default().append(&response["data"][id]) {
                    Some(Page::Next(token)) => {
                        tokens[id] = json!(token);
                        true
                    }
                    Some(Page::Done(rows)) => {
                        complete[id] = V::Array(rows);
                        false
                    }
                    None => false,
                }
            });
            if pending.is_empty() {
                break;
            }
        }
        Ok(complete)
    }
}
