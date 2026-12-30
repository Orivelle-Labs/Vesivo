//! Derive a directory from visible group senders only. Do not read message
//! bodies into the settings editor, request contacts, or extend any grant.
use super::*;

impl Service {
    pub(crate) fn communication_group_start(&self, chat: &V) -> Result<Option<i64>> {
        if chat["chatType"] != "group"
            || !self.chat_allowed(chat)
            || !yes(&chat["actions"]["read_context"])
        {
            return Ok(None);
        }
        let mut since = None;
        for g in self.grants()? {
            if g["decision"] == "allowed"
                && !yes(&g["collectionPaused"])
                && read_deadline(&g) > self.now()
                && items(&g["chatIds"]).contains(&chat["chatId"])
                && let Ok(start) = self.local_read_start_ms(chat, &g)
            {
                since = Some(since.map_or(start, |s: i64| s.min(start)));
            }
        }
        Ok(since)
    }

    pub(crate) fn communication_senders(&self, chat: &V) -> Result<Vec<(String, String)>> {
        let Some(start) = self.communication_group_start(chat)? else {
            return Ok(Vec::new());
        };
        let store = self.current_store()?;
        let names = self.contact_names()?;
        let mut stmt = store.db.prepare(
            "SELECT json_extract(message_json,'$.sender.id') AS sender
               FROM messages WHERE account_key=? AND chat_id=?
               AND json_extract(message_json,'$.createTimeMs')>=?
               AND json_extract(message_json,'$.sender.type')='user'
               AND json_extract(message_json,'$.msgType')<>'system'
               AND COALESCE(json_extract(message_json,'$.deleted'),0)=0
               AND COALESCE(json_extract(message_json,'$.bodyDeleted'),0)=0
               AND json_extract(message_json,'$.sender.id')<>?
               GROUP BY sender ORDER BY MIN(first_seen_ms),sender",
        )?;
        let ids = stmt.query_map(
            params![store.key, s(&chat["chatId"]), start, store.owner],
            |r| r.get::<_, String>(0),
        )?;
        let mut members = Vec::new();
        let mut unknown = 0;
        for id in ids {
            let id = id?;
            if !platform_id(&json!(id), "ou_") {
                continue;
            }
            let name = names.get(&id).cloned().unwrap_or_else(|| {
                unknown += 1;
                format!("群成员 {unknown}")
            });
            members.push((id, name));
        }
        Ok(members)
    }
}
