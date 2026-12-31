//! Local topic browsing. The renderer gets one page, never a copy of the
//! account's search corpus. All search state is discarded after this request.
use super::*;

const VISIBLE: &str = include_str!("visible.sql");
const DIRECTORY: &str = include_str!("directory.sql");
const THREAD: &str = include_str!("thread.sql");

type Names = HashMap<String, String>;

struct Topics<'a> {
    store: &'a Store,
    chat: &'a str,
    since: i64,
    now: i64,
    names: Names,
    query: String,
}

// Match the conversation's visible text, including rich cards and posts.
pub(super) fn body(m: &V) -> &str {
    m["text"]
        .as_str()
        .filter(|t| !t.is_empty())
        .or_else(|| m["richText"].as_str().filter(|t| !t.is_empty()))
        .unwrap_or_else(|| vision::content(m))
}

fn snippet(text: &str, query: &str) -> String {
    // Locate in lowercase, slice in the original text. Never use byte
    // offsets returned by case conversion on the original UTF-8 string.
    let start = if query.is_empty() {
        0
    } else {
        let at = text.to_lowercase().find(query).unwrap_or(0);
        let mut consumed = 0;
        text.chars()
            .take_while(|ch| {
                consumed += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
                consumed <= at
            })
            .count()
            .saturating_sub(8)
    };
    let mut chars = text.chars().skip(start);
    let mut out = if start > 0 {
        "…".to_owned()
    } else {
        String::new()
    };
    out.extend(chars.by_ref().take(128));
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

impl Service {
    fn topics<'a>(&'a self, p: &'a V) -> Result<Topics<'a>> {
        if !platform_id(&p["chatId"], "oc_")
            || !stable_id(&p["chatId"])
            || p.get("query").is_some_and(|q| {
                !q.as_str()
                    .is_some_and(|s| s.chars().count() <= 80 && !s.chars().any(char::is_control))
            })
        {
            return fail("validation", "话题搜索范围或关键词无效。");
        }
        self.require_identity()?;
        let now = self.now();
        let chat = s(&p["chatId"]);
        let c = self
            .chats()?
            .into_iter()
            .find(|c| {
                c["chatId"] == chat
                    && c["chatType"] == "group"
                    && yes(&c["selectable"])
                    && yes(&c["selected"])
                    && c["decision"] == "allowed"
                    && !yes(&c["paused"])
            })
            .ok_or_else(|| safe_error("permission"))?;
        // Collection, model processing and handoff can be paused separately.
        // None is required for reading an already-authorized local history.
        let g = self
            .grants()?
            .into_iter()
            .find(|g| {
                g["decision"] == "allowed"
                    && read_deadline(g) > now
                    && (g["scope"] == "global") == (c["readMode"] == "inherit")
                    && items(&g["chatIds"]).iter().any(|id| id == chat)
            })
            .ok_or_else(|| safe_error("permission"))?;
        let since = self
            .local_read_start_ms(&c, &g)?
            .max(retention::cutoff(now));
        let store = self.current_store()?;
        let mut names = self.contact_names()?;
        store.group_aliases(chat, &mut names)?;
        Ok(Topics {
            store,
            chat,
            since,
            now,
            names,
            // Match the single spaces in TopicText even when a pasted
            // phrase contains multiple spaces or a non-breaking space.
            query: s(&p["query"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        })
    }

    // Pending is a property of a live conversation turn. An expired approval
    // can still have an actionable draft. Never count a closed, merged or
    // unrelated task, or let a task give an out-of-scope message visibility.
    fn pending_targets(&self, account: &str, chat: &str) -> Result<String> {
        Ok(self.db.query_row(
            "SELECT json_group_array(json_array(json_extract(task_json,'$.threadId'),
                 coalesce(json_extract(task_json,'$.pendingCalls[0].arguments.parentMessageId'),
                          json_extract(task_json,'$.source.messageIds[#-1]'))))
             FROM agent_tasks WHERE account_key=? AND chat_id=?
               AND (business_key GLOB 'inbox:*' OR business_key GLOB 'focus-reply:*')
               AND status NOT IN ('completed','cancelled')
               AND NOT (status='paused' AND coalesce(json_extract(task_json,'$.pauseSource'),'')='takeover')
               AND NOT coalesce(json_extract(task_json,'$.bodyDeleted'),0)
               AND NOT coalesce(json_extract(task_json,'$.handledClosed'),0)
               AND coalesce(json_extract(task_json,'$.mergedInto'),'')=''
               AND json_type(task_json,'$.threadId')='text'",
            params![account, chat], |r| r.get(0),
        )?)
    }

    pub(crate) fn topic_page(&self, p: &V) -> Result<V> {
        let (offset, limit) = page_range(p, "话题分页范围无效。")?;
        let filter = p.get("filter").map(s).unwrap_or("all");
        if !matches!(filter, "all" | "at" | "pending" | "mine")
            || p.get("threadId")
                .is_some_and(|id| !topic::valid(id) || p.get("offset").is_some())
        {
            return fail("validation", "话题筛选条件无效。");
        }
        let scope = self.topics(p)?;
        let pending = self.pending_targets(&scope.store.key, scope.chat)?;
        scope.directory(filter, p["threadId"].as_str(), offset, limit, &pending)
    }

    pub(super) fn topic_messages(&self, p: &V, offset: usize, limit: usize) -> Result<V> {
        if p.get("query").is_some_and(|q| s(q).trim().is_empty())
            || p.get("hitIndex")
                .is_some_and(|idx| p.get("query").is_none() || !integer(idx, 0, i64::MAX))
            || p.get("anchorMessageId").is_some_and(|id| {
                p.get("query").is_some() || !stable_id(id) || !platform_id(id, "om_")
            })
        {
            return fail("validation", "话题匹配位置无效。");
        }
        let scope = self.topics(p)?;
        let thread = s(&p["threadId"]);
        let hits = scope.matches(Some(thread))?;
        let index = p["hitIndex"]
            .as_u64()
            .unwrap_or(u64::MAX)
            .min(hits.len().saturating_sub(1) as u64) as usize;
        let hit = hits.get(index);
        let anchor = hit
            .map(String::as_str)
            .or_else(|| p["anchorMessageId"].as_str());
        let mut page = scope.history(thread, anchor, offset, limit)?;
        if !scope.query.is_empty() {
            page["hitCount"] = json!(hits.len());
            page["hitIndex"] = json!(index);
            if let Some(hit) = hit {
                page["hitMessageId"] = json!(hit);
            }
        }
        Ok(page)
    }
}

impl Store {
    // The unfiltered conversation numbers unnamed peers by first observation.
    // Preserve these aliases across topics without decoding the group history.
    fn group_aliases(&self, chat: &str, names: &mut Names) -> Result<()> {
        let mut query = self.db.prepare_cached(
            "SELECT json_extract(message_json,'$.sender.id') AS peer
             FROM messages WHERE account_key=?1 AND chat_id=?2
               AND json_extract(message_json,'$.msgType')!='system'
               AND NOT (peer=?3 AND json_extract(message_json,'$.sender.type')='user')
               AND trim(peer)<>''
             ORDER BY first_seen_ms,message_id",
        )?;
        let mut rows = query.query(params![self.key, chat, self.owner])?;
        let mut number = 0;
        while let Some(r) = rows.next()? {
            names.entry(r.get(0)?).or_insert_with(|| {
                number += 1;
                format!("群成员 {number}")
            });
        }
        Ok(())
    }

    pub(super) fn scoped_quote(
        &self,
        m: &V,
        group: bool,
        names: &Names,
        since: Option<i64>,
    ) -> Result<Option<V>> {
        if let (Some(since), Some(parent)) = (since, quotes::parent(m)) {
            // The quote view already checks chat, thread, identity, deletion
            // and chronology. Enforce the current read/retention floor too.
            let before: bool = self.db.query_row(
                "SELECT EXISTS (
                    SELECT 1 FROM messages WHERE account_key=?1 AND chat_id=?2 AND message_id=?3
                      AND coalesce(json_extract(message_json,'$.createTimeMs'),0)<?4
                    UNION ALL
                    SELECT 1 FROM message_quotes WHERE account_key=?1 AND chat_id=?2 AND message_id=?3
                      AND coalesce(json_extract(message_json,'$.createTimeMs'),0)<?4
                 )",
                params![self.key,s(&m["chatId"]),parent,since], |r| r.get(0),
            )?;
            if before {
                return Ok(Some(json!({"unavailable":true,"canRestore":false})));
            }
        }
        self.quote_view(m, group, names)
    }
}

impl Topics<'_> {
    fn sender<'a>(&'a self, m: &V) -> &'a str {
        if m["msgType"] == "system" {
            "系统"
        } else if m["sender"]["id"] == self.store.owner && m["sender"]["type"] == "user" {
            "我"
        } else {
            self.names
                .get(s(&m["sender"]["id"]))
                .map_or("群成员", String::as_str)
        }
    }

    fn text(&self, m: &V) -> String {
        display::resolve(body(m), m, &self.store.owner, &self.names)
    }

    fn root(&self, mid: Option<String>) -> Result<Option<V>> {
        mid.map(|id| {
            self.store
                .stored_message(self.chat, &id)?
                .ok_or_else(store::invalid_store)
        })
        .transpose()
    }

    // SQLite lower() only folds ASCII. Stream one authorized message at a
    // time through the same mention/speaker projection as the chat, keeping
    // only matching IDs. A directory page without a query skips this scan.
    fn matches(&self, thread: Option<&str>) -> Result<Vec<String>> {
        if self.query.is_empty() {
            return Ok(Vec::new());
        }
        // Directory matches form an unordered set. Sorting the complete
        // group here would spool the bodies, even for an empty result.
        let order = if thread.is_some() {
            "AND tid=?5 ORDER BY created, seen, mid DESC"
        } else {
            ""
        };
        let mut query = self
            .store
            .db
            .prepare_cached(&format!("{VISIBLE} {order}"))?;
        let mut rows = match thread {
            Some(id) => {
                query.query(params![self.store.key, self.chat, self.since, self.now, id])?
            }
            None => query.query(params![self.store.key, self.chat, self.since, self.now])?,
        };
        let mut matches = Vec::new();
        while let Some(r) = rows.next()? {
            let m = parse(&r.get::<_, String>("msg")?)?;
            let root = r.get_ref("root")?.data_type() != rusqlite::types::Type::Null;
            if self.sender(&m).to_lowercase().contains(&self.query)
                || topic::TopicText::new(&self.text(&m)).matches(&self.query, root)
            {
                matches.push(r.get("mid")?);
            }
        }
        Ok(matches)
    }

    fn directory(
        &self,
        filter: &str,
        thread: Option<&str>,
        offset: usize,
        limit: usize,
        pending: &str,
    ) -> Result<V> {
        let hits = if self.query.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&self.matches(None)?)?)
        };
        let mut query = self
            .store
            .db
            .prepare_cached(&format!("WITH visible AS ({VISIBLE}) {DIRECTORY}"))?;
        let mut rows = query.query(params![
            self.store.key,
            self.chat,
            self.since,
            self.now,
            hits,
            pending,
            self.store.owner,
            filter,
            limit,
            thread,
            offset,
        ])?;
        let mut topics = Vec::new();
        let mut counts = V::Null;
        let mut start = 0usize;
        while let Some(r) = rows.next()? {
            if counts.is_null() {
                counts = json!({"all":r.get::<_,usize>("total")?,"at":r.get::<_,usize>("mentions")?,
                    "pending":r.get::<_,usize>("waiting")?,"mine":r.get::<_,usize>("own")?});
                start = r.get("start")?;
            }
            let Some(id) = r.get::<_, Option<String>>("tid")? else {
                break;
            };
            let root = self.root(r.get("root")?)?;
            let titles = topic::titles(root.as_slice(), |m| self.text(m));
            let preview = self
                .store
                .stored_message(self.chat, &r.get::<_, String>("preview")?)?
                .ok_or_else(store::invalid_store)?;
            // A search excerpt must include its hit even when the hit is in
            // the heading. Only suppress a repeated title on the root itself.
            let skip_heading = self.query.is_empty()
                && root
                    .as_ref()
                    .is_some_and(|m| m["messageId"] == preview["messageId"]);
            let text = topic::TopicText::new(&self.text(&preview));
            let mut row = json!({
                "threadId":id, "threadTitle":titles.get(&id).map_or("",String::as_str),
                "lastMessageAtMs":r.get::<_,i64>("latest")?, "messageCount":r.get::<_,usize>("size")?,
                "mentionedMe":r.get::<_,bool>("at_me")?, "participated":r.get::<_,bool>("mine")?,
                "pending":r.get::<_,bool>("pending")?, "hitCount":r.get::<_,usize>("hits")?,
                "messageId":preview["messageId"],"senderName":self.sender(&preview),
                "snippet":snippet(text.preview(skip_heading), &self.query),
            });
            if let Some(root) = root {
                row["rootCreatedAtMs"] = root["createTimeMs"].clone();
            }
            topics.push(row);
        }
        Ok(json!({"topics":topics,"total":counts[filter],"counts":counts,"offset":start}))
    }

    fn history(
        &self,
        thread: &str,
        anchor: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<V> {
        let mut query = self
            .store
            .db
            .prepare_cached(&format!("WITH visible AS ({VISIBLE} AND tid=?5) {THREAD}"))?;
        let mut rows = query.query(params![
            self.store.key,
            self.chat,
            self.since,
            self.now,
            thread,
            anchor,
            limit,
            offset,
        ])?;
        let mut ids = Vec::new();
        let mut total = 0usize;
        let mut start = 0usize;
        let mut root = None;
        while let Some(r) = rows.next()? {
            if ids.is_empty() {
                total = r.get("total")?;
                root = self.root(r.get("title_id")?)?;
                start = r.get("start")?;
            }
            if let Some(id) = r.get::<_, Option<String>>("mid")? {
                ids.push(id);
            }
        }
        let titles = topic::titles(root.as_slice(), |m| self.text(m));
        let mut page = self.store.messages(self.chat, Some(&json!(ids)))?;
        page.sort_by_key(|m| std::cmp::Reverse((n(&m["createTimeMs"]), n(&m["firstSeenMs"]))));
        let messages = self.store.display_messages(
            page,
            true,
            &self.names,
            &titles,
            true,
            Some(self.since),
        )?;
        Ok(json!({"messages":messages,"total":total,"offset":start}))
    }
}
