//! Feishu's chat history contains topic roots. Replies require a separate
//! history query per thread, with no server-side time filter. A thread owns
//! its own overlap and page tokens, but shares the chat's grant and budget.
use super::*;
use crate::topic;
use std::collections::{BTreeMap, VecDeque};

const VISIBILITY_RETRY_SEC: i64 = 5 * 60;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Scan {
    // The front entry is the current thread and its inclusive lower bound.
    // Empty means that we're still reading the chat's root messages.
    queue: VecDeque<(String, i64)>,
    // A false entry is only a visibility check, never a reply watermark.
    pub(super) checked: BTreeMap<String, bool>,
    pub(super) page_count: usize,
    pub(super) lookup_mode: bool,
}

impl Scan {
    pub(super) fn current(&self) -> Option<&str> {
        self.queue.front().map(|(thread, _)| thread.as_str())
    }
}

impl Store {
    // A new reply does not move its root into the chat's next time range.
    // Rotate known threads by their last *completed* query, including after
    // restart. Both the completion receipt and the messages are written in
    // commit_window's transaction. Once receipts age out, safely rescan the
    // retained interval; an overlap cannot create a second inbox event.
    fn thread_candidates(
        &self,
        chat: &str,
        cutoff: i64,
        end: i64,
        fresh: &[&str],
        capacity: usize,
        continuous: bool,
    ) -> Result<Vec<(String, i64, bool)>> {
        // A root can recur in the chat's overlap. Prioritize it only on
        // first discovery; a duplicate retains its own watermark and any
        // visibility backoff, even if its old body is no longer available.
        // When search alone rediscovered an old thread, start at the time
        // of opt-in. An ordinary root or a separately retained message keeps
        // the usual read range. A mention is not a completed thread scan.
        let mut q = self.db.prepare_cached(
            "WITH known AS (
                SELECT json_extract(message_json,'$.threadId') AS thread,
                       max(json_extract(message_json,'$.createTimeMs')) AS latest,
                       count(*) AS total
                  FROM messages WHERE account_key=?1 AND chat_id=?2
                   AND CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.threadId') END='text'
                   AND json_extract(message_json,'$.createTimeMs') BETWEEN ?3 AND ?4
                 GROUP BY 1
             ), mentions AS (
                SELECT json_extract(message_json,'$.threadId') AS thread,
                       max(json_extract(message_json,'$.createTimeMs')) AS mention,
                       min(json_extract(message_json,'$.mentionEnabledAtMs')+1) AS earliest,
                       count(*) AS hits
                  FROM messages WHERE ?8 AND account_key=?1 AND chat_id=?2
                   AND CASE WHEN json_valid(message_json) THEN json_type(message_json,'$.mentionEnabledAtMs') END='integer'
                   AND json_extract(message_json,'$.createTimeMs') BETWEEN ?3 AND ?4
                 GROUP BY 1
             ), checked AS (
                SELECT t.key AS thread,
                       max(CASE WHEN t.value=1 THEN json_extract(r.summary_json,'$.endTimeSec') END) AS through,
                       max(CASE WHEN t.value=0 THEN json_extract(r.summary_json,'$.endTimeSec') END) AS hidden
                  FROM sync_runs r, json_each(r.summary_json,'$.threads') t
                 WHERE r.account_key=?1 AND r.chat_id=?2
                   AND CASE WHEN json_valid(r.summary_json) THEN json_type(r.summary_json,'$.threads') END='object'
                 GROUP BY 1
             ), candidates AS (
                SELECT thread,latest,NULL AS incoming,coalesce(mention,0) AS mention,
                       CASE WHEN hits=total THEN earliest ELSE 0 END AS earliest
                  FROM known LEFT JOIN mentions USING(thread)
                UNION ALL
                SELECT value,0,key,0,0 FROM json_each(?6) WHERE value NOT IN (SELECT thread FROM known)
             )
             SELECT candidates.thread,
                    max((coalesce(checked.through,0)-2)*1000,
                        CASE WHEN ?8 AND earliest>0 AND candidates.thread NOT IN (SELECT value FROM json_each(?6))
                             THEN earliest ELSE 0 END),
                    incoming IS NOT NULL
               FROM candidates LEFT JOIN checked USING(thread)
              WHERE checked.hidden IS NULL OR checked.hidden < checked.through OR checked.hidden<=?5
              ORDER BY 3 DESC,incoming,
                       (?8 AND mention>coalesce(checked.through,0)*1000) DESC,
                       coalesce(checked.through,0),latest,candidates.thread LIMIT ?7",
        )?;
        Ok(q.query_map(
            params![
                self.key,
                chat,
                cutoff,
                end,
                end / 1000 - VISIBILITY_RETRY_SEC,
                json!(fresh).to_string(),
                capacity + fresh.len(),
                continuous
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
        .collect::<rusqlite::Result<_>>()?)
    }
}

impl Window<'_> {
    // A list row may have chat_mode=group without group_message_type. A
    // regular chat can also contain individual topics, so a thread ID alone
    // scopes the message, but cannot identify the group's display mode.
    fn needs_group_mode(&self, service: &Service, view: &V, active: bool) -> Result<bool> {
        let checked: Option<i64> = service.db.query_row(
            "SELECT json_extract(chat_json,'$.messageModeCheckedAtMs') FROM discovered WHERE account_key=? AND chat_id=?",
            params![self.account, self.chat], |row| row.get(0),
        )?;
        // Trust an explicit directory field. For details, cache successes
        // and failures across list refreshes, and retry only on activity.
        Ok(checked.map_or(view["groupMessageType"].is_null(), |at| {
            active && service.now().saturating_sub(at) >= 5 * 60_000
        }))
    }

    pub(super) fn refresh_group_mode(
        &mut self,
        service: &mut Service,
        view: &V,
        messages: &[V],
    ) -> Result<()> {
        if view["chatMode"] != "group"
            || self.requests >= n(&self.grant["maxRequestsPerWindow"])
            || self.received >= n(&self.grant["maxMessagesPerWindow"])
            // Let the draft use any remaining reads for its attachments.
            || messages.iter().any(|m| vision::visual(m) || cloud::attached(m))
        {
            return Ok(());
        }
        let now = service.now();
        self.charge(service)?;
        let result = service.feishu("groupMessageType", &json!({"chatId":self.chat}));
        self.allowed(service)?;
        let mode = result
            .ok()
            .filter(|r| {
                yes(&r["ok"])
                    && r["identity"] == "user"
                    && r["data"]["chatId"] == self.chat
                    && matches!(s(&r["data"]["groupMessageType"]), "chat" | "thread")
            })
            .map(|r| r["data"]["groupMessageType"].clone());
        service.db.execute(
            "UPDATE discovered SET chat_json=json_set(chat_json,'$.messageModeCheckedAtMs',?1,
             '$.groupMessageType',coalesce(?2,json_extract(chat_json,'$.groupMessageType')))
             WHERE account_key=?3 AND chat_id=?4 AND json_extract(chat_json,'$.chatMode')='group'",
            params![now, mode.as_ref().map(s), self.account, self.chat],
        )?;
        self.inserted |= mode.is_some_and(|mode| mode != view["groupMessageType"]);
        Ok(())
    }

    fn schedule_threads(
        &self,
        service: &Service,
        view: &V,
        pages: &mut pagination::Pages,
        cutoff: i64,
        end: i64,
    ) -> Result<()> {
        let mut fresh: Vec<_> = pages
            .by_id
            .values()
            .filter(|m| {
                !yes(&m["deleted"])
                    && !yes(&m["bodyDeleted"])
                    && topic::valid(&m["threadId"])
                    && n(&m["createTimeMs"]) >= cutoff
            })
            .map(|m| (n(&m["createTimeMs"]), s(&m["threadId"])))
            .collect();
        fresh.sort_unstable();
        let mut seen = HashSet::new();
        let fresh: Vec<_> = fresh
            .into_iter()
            .map(|(_, id)| id)
            .filter(|&id| seen.insert(id))
            .collect();
        // Reserve a turn for older topics even when the group is busy.
        // Unvisited roots persist as ordinary messages and sort first next
        // time. A finite baseline must cover every new root or fail intact.
        let remaining = (n(&self.grant["maxRequestsPerWindow"]) - self.requests) as usize;
        let continuous = continuous_inbox(&self.grant);
        let mut capacity = if continuous {
            remaining.max(1)
        } else {
            remaining
        };
        let mut candidates = service
            .current_store()?
            .thread_candidates(self.chat, cutoff, end, &fresh, capacity, continuous)?;
        candidates.retain(|(id, _, _)| topic::valid(&json!(id)));
        let activity = !fresh.is_empty()
            || view["groupMessageType"] == "thread"
                && pages.by_id.values().any(|m| m["msgType"] != "system");
        pages.threads.lookup_mode = view["chatMode"] == "group"
            && (activity || !candidates.is_empty() && view["groupMessageType"].is_null())
            && self.needs_group_mode(service, view, activity)?;
        // An active group can permanently fill every window. Only reserve a
        // lookup on continuous reads that still have room for two threads.
        if continuous && pages.threads.lookup_mode && capacity > 2 {
            capacity -= 1;
        }
        let new = candidates.partition_point(|(_, _, incoming)| *incoming);
        if !continuous && new > capacity {
            return Err(safe_error("permission"));
        }
        if continuous && capacity > 1 && new >= capacity && candidates.len() > new {
            candidates.swap(capacity - 1, new);
        }
        for (id, since, _) in candidates.into_iter().take(capacity) {
            pages.threads.queue.push_back((id, since.max(cutoff)));
        }
        Ok(())
    }

    // Return true only after the chat and every selected thread have
    // completed. All unfinished chains use the existing in-memory handoff.
    pub(super) fn collect_page(
        &self,
        service: &Service,
        view: &V,
        pages: &mut pagination::Pages,
        response: &V,
        history: i64,
        end: i64,
    ) -> Result<bool> {
        if !yes(&response["ok"]) {
            let code = &response["code"];
            // Feishu 230073 means this particular topic is not visible.
            // Only isolate an explicit denial on the first request. A lost
            // continuation must still discard its incomplete page chain.
            if matches!(s(&response["kind"]), "business" | "permission")
                && (code == 230073 || code == "230073")
            {
                if pages.token.is_null()
                    && let Some((id, _)) = pages.threads.queue.pop_front()
                {
                    pages.threads.checked.insert(id, false);
                    return Ok(pages.threads.queue.is_empty());
                }
                return Err(safe_error("permission"));
            }
            return Err(safe_error(response["kind"].as_str().unwrap_or("protocol")));
        }
        let page = &response["data"];
        if response["identity"] != "user" || !page["hasMore"].is_boolean() {
            return Err(safe_error("protocol"));
        }
        let end = end.saturating_mul(1000);
        let mut since = history.saturating_mul(1000);
        if yes(&self.grant["automatic"]) {
            since = since.max(n(&self.grant["approvedAtMs"]).saturating_add(1));
        }
        let cutoff = retention::cutoff(service.now());
        let thread = pages.threads.queue.front();
        if let Some((_, start)) = thread {
            since = since.max(*start).max(cutoff);
        }
        let rows = items(&page["items"]);
        // Threads are requested newest first. A whole page before this
        // thread's lower bound proves that no older page can add a reply.
        let mut past_start = thread.is_some() && !rows.is_empty();
        for message in rows {
            store::validate_message(message, self.chat)?;
            if thread.is_some_and(|(id, _)| message["threadId"] != *id) {
                return fail("protocol", "回复所属话题无法核对。");
            }
            let time = n(&message["createTimeMs"]);
            if time < since {
                continue;
            }
            past_start = false;
            if time > end {
                continue;
            }
            let mid = s(&message["messageId"]);
            if let Some(known) = pages.by_id.get_mut(mid) {
                if !topic::same(known, message) {
                    return fail("protocol", "同一消息出现在不同话题中。");
                }
                // A recall supersedes the body in either pagination order.
                if yes(&message["deleted"]) && known["createTimeMs"] == message["createTimeMs"] {
                    known["deleted"] = json!(true);
                }
                pages.duplicates += 1;
            } else {
                pages.by_id.insert(mid.to_owned(), message.clone());
            }
        }
        pages.threads.page_count += 1;
        if yes(&page["hasMore"]) {
            let token = s(&page["nextPageToken"]);
            if token.is_empty()
                || token.encode_utf16().count() > 8192
                || !pages.seen_tokens.insert(token.to_owned())
            {
                return Err(safe_error("protocol"));
            }
            if !past_start {
                pages.token = page["nextPageToken"].clone();
                return Ok(false);
            }
        }
        pages.token = V::Null;
        pages.seen_tokens.clear();
        if let Some((id, _)) = pages.threads.queue.pop_front() {
            pages.threads.checked.insert(id, true);
        } else if view["chatType"] == "group" {
            self.schedule_threads(service, view, pages, cutoff, end)?;
        }
        Ok(pages.threads.queue.is_empty())
    }
}
