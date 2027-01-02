//! Only a direct Feishu reply edge can expose a cached message. It is never
//! part of normal history, discovery, unread counts, triggers or send targets.
use super::*;

pub(super) fn parent(m: &V) -> Option<&str> {
    let id = &m["parentId"];
    (!yes(&m["deleted"])
        && !yes(&m["bodyDeleted"])
        && m["messageId"] != *id
        && platform_id(id, "om_")
        && stable_id(id))
    .then(|| s(id))
}

impl Store {
    pub(super) fn known_message(&self, id: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE account_key=?1 AND message_id=?2)
                 OR EXISTS(SELECT 1 FROM message_quotes WHERE account_key=?1 AND message_id=?2)",
            params![self.key, id],
            |row| row.get(0),
        )?)
    }

    // A cached live reply may enter normal history for the first time.
    // A removed one must not authorize another lookup from a stale page.
    pub(super) fn skip_reply_lookup(&self, id: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE account_key=?1 AND message_id=?2)
                 OR EXISTS(SELECT 1 FROM message_quotes WHERE account_key=?1 AND message_id=?2
                    AND (json_extract(message_json,'$.deleted') OR json_extract(message_json,'$.bodyDeleted')))",
            params![self.key, id],
            |row| row.get(0),
        )?)
    }

    // Return true only for a newly stored body, within the caller's transaction.
    pub(super) fn cache_quote(&self, chat: &str, m: &V) -> Result<bool> {
        store::validate_message(m, chat)?;
        // Never cache attachment handles, document permissions or further
        // reply edges. Recall responses sometimes still contain the old body.
        let mut quote = store::message_identity(m);
        if yes(&m["deleted"]) {
            quote["deleted"] = json!(true);
        } else {
            // Matching a verified reply needs its parent ID. Classify before
            // discarding that edge and never trust a source from the wire.
            quote["source"] = json!(self.classify(m)?);
            for key in [
                "text",
                "richText",
                "mentionRefs",
                "mentionOpenIds",
                "mentionsAll",
            ] {
                if let Some(value) = m.get(key) {
                    quote[key] = value.clone();
                }
            }
        }
        let inserted = self.db.execute(
            "INSERT OR IGNORE INTO message_quotes VALUES (?,?,?,?)",
            params![self.key, chat, s(&m["messageId"]), quote.to_string()],
        )?;
        Ok(inserted == 1 && data::has_body(&quote))
    }

    fn cached_parent(&self, m: &V) -> Result<Option<V>> {
        let Some(id) = parent(m) else { return Ok(None) };
        let chat = s(&m["chatId"]);
        let raw: Option<String> = self.db.prepare_cached(
            "SELECT message_json FROM message_quotes WHERE account_key=? AND chat_id=? AND message_id=?",
        )?.query_row(params![self.key,chat,id], |row| row.get(0)).optional()?;
        let Some(raw) = raw else { return Ok(None) };
        let mut q = parse(&raw)?;
        store::validate_message(&q, chat)?;
        if q["messageId"] != id
            || !crate::topic::same(&q, m)
            || n(&q["createTimeMs"]) > n(&m["createTimeMs"])
        {
            return Ok(None);
        }
        if q["source"].is_null() {
            q["source"] = json!(self.classify(&q)?);
        }
        q["eligibleForReply"] = json!(false);
        q["baseline"] = json!(false);
        Ok(Some(q))
    }

    pub(super) fn quote_view(
        &self,
        m: &V,
        group: bool,
        names: &HashMap<String, String>,
    ) -> Result<Option<V>> {
        let Some(id) = parent(m) else { return Ok(None) };
        let q = match self.stored_message(s(&m["chatId"]), id)? {
            Some(mut q) => {
                q["source"] = json!(self.classify(&q)?);
                Some(q)
            }
            None => self.cached_parent(m)?,
        };
        let Some(q) = q.filter(|q| {
            q["chatId"] == m["chatId"]
                && q["messageId"] == id
                && crate::topic::same(q, m)
                && n(&q["createTimeMs"]) <= n(&m["createTimeMs"])
        }) else {
            return Ok(Some(
                json!({"unavailable":true,"canRestore":!self.known_message(id)?}),
            ));
        };
        if yes(&q["deleted"]) || yes(&q["bodyDeleted"]) {
            return Ok(Some(
                json!({"msgType":q["msgType"],"deleted":yes(&q["deleted"]),"bodyDeleted":yes(&q["bodyDeleted"])}),
            ));
        }
        let source = s(&q["source"]);
        let mut view = json!({"source":source,"msgType":q["msgType"]});
        if group && source == "peer" {
            view["senderName"] = json!(
                names
                    .get(s(&q["sender"]["id"]))
                    .map_or("群成员", String::as_str)
            );
        }
        if let Some(text) = q["text"].as_str().or_else(|| q["richText"].as_str()) {
            view["text"] = json!(display::resolve(text, &q, &self.owner, names));
        }
        Ok(Some(view))
    }
}

impl Service {
    // Only local direct replies to these IDs, never neighbouring messages.
    pub(crate) fn local_replies(&self, chat: &str, replies: &V, through: i64) -> Result<Vec<V>> {
        if items(replies).is_empty() {
            return Ok(vec![]);
        }
        let store = self.current_store()?;
        let mut query = store.db.prepare_cached(
            "SELECT m.message_id FROM messages m
             LEFT JOIN messages p ON p.account_key=m.account_key AND p.chat_id=m.chat_id
                AND p.message_id=json_extract(m.message_json,'$.parentId')
             LEFT JOIN message_quotes q ON q.account_key=m.account_key AND q.chat_id=m.chat_id
                AND q.message_id=json_extract(m.message_json,'$.parentId')
             WHERE m.account_key=? AND m.chat_id=? AND m.baseline=0 AND m.first_seen_ms<=?
               AND json_extract(m.message_json,'$.parentId') IN (SELECT value FROM json_each(?))
               AND (p.message_id IS NOT NULL OR q.message_id IS NOT NULL)
               AND json_extract(m.message_json,'$.threadId') IS
                   json_extract(coalesce(p.message_json,q.message_json),'$.threadId')",
        )?;
        let ids = query
            .query_map(
                params![store.key, chat, through, replies.to_string()],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        store.messages(chat, Some(&json!(ids)))
    }

    // The caller supplies already scoped local messages. Add only missing
    // direct parents of the requested rows, never a recursive history search.
    pub(crate) fn include_cached_quotes(
        &self,
        chat: &str,
        messages: &mut Vec<V>,
        ids: &V,
    ) -> Result<()> {
        let store = self.current_store()?;
        let mut known: HashSet<_> = messages.iter().map(|m| s(&m["messageId"])).collect();
        let requested: HashSet<_> = items(ids).iter().map(s).collect();
        let mut parents = Vec::new();
        for m in messages
            .iter()
            .filter(|m| m["chatId"] == chat && requested.contains(s(&m["messageId"])))
        {
            if let Some(id) = parent(m)
                && !known.contains(id)
                && let Some(q) = store.cached_parent(m)?
            {
                known.insert(id);
                parents.push(q);
            }
        }
        messages.extend(parents);
        Ok(())
    }
}
