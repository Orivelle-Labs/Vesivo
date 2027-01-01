use super::*;
use std::time::{Duration, Instant};
mod images;
mod mentions;
pub(super) use mentions::Scan as MentionScan;
mod pagination;
mod quotes_read;
mod reactions;
mod threads;
pub(super) use pagination::Pending;

enum RestoreTarget {
    Details(V),
    Quote(V),
}

struct Window<'a> {
    grant: V,
    account: String,
    epoch: u64,
    id: String,
    chat: &'a str,
    requests: i64,
    received: i64,
    inserted: bool,
}
impl Store {
    fn open_window(&self, view: &V, grant: &V, now: i64) -> Result<(i64, i64, bool)> {
        let approved = n(&grant["earliestReadSec"]);
        let chat = s(&view["chatId"]);
        let original = match self.chat(chat)? {
            Some(chat) => chat,
            None => self.select_chat(chat, s(&view["chatType"]), approved)?,
        };
        if original["chatType"] != view["chatType"] {
            return Err(safe_error("permission"));
        }
        let history = n(&original["historyStartSec"]);
        if grant["scope"].is_null() && approved < history {
            return fail(
                "permission",
                "已有基线不能自动扩展到更早历史，请另行规划明确的数据范围。",
            );
        }
        let history = history.max(approved);
        if yes(&grant["automatic"]) && !yes(&original["baselineDone"]) {
            // An automatic grant's baseline is the instant of consent, not
            // the (possibly much later) first successful network read.
            self.commit_window(
                chat,
                (&[], &[]),
                history,
                true,
                &mut json!({"baseline":true,"requestCount":0,"endTimeSec":history}),
                now,
            )?;
        }
        let c = self.chat(chat)?.ok_or_else(|| safe_error("storage"))?;
        let checkpoint = c["checkpointSec"].as_i64().unwrap_or(history);
        let baseline = !yes(&c["baselineDone"]);
        Ok((history, checkpoint, baseline))
    }
}

impl Window<'_> {
    fn grant_id(&self) -> &str {
        s(&self.grant["grantId"])
    }
    fn allowed(&self, service: &Service) -> Result<()> {
        if service.cancelled()
            || service.epoch != self.epoch
            || service.active_key()? != self.account
        {
            return fail("process", "读取已取消。");
        }
        if service.grant_for(self.grant_id(), self.chat)? != self.grant {
            return fail("permission", "读取许可已变化。");
        }
        Ok(())
    }
    fn reserve(&self, service: &mut Service) -> Result<()> {
        let id = self.grant_id();
        let now = service.now();
        service.inbox_atomic(|s|{
            if self.grant["scope"]=="global"{
                s.db.execute("INSERT OR IGNORE INTO usage(grant_id,chat_id) VALUES (?,?)",params![id,self.chat])?;
            }
            let usage=s.db.query_row("SELECT windows_used,last_started_ms FROM usage WHERE grant_id=? AND chat_id=?",params![id,self.chat],
                |r| Ok((r.get::<_,i64>(0)?,r.get::<_,Option<i64>>(1)?))).optional()?;
            if !usage.is_some_and(|(used,last)|has_read_window(&self.grant,used) &&
                last.is_none_or(|at|now.saturating_sub(at)>=n(&self.grant["minIntervalMs"]))) {
                return fail("permission","窗口额度已耗尽或尚未达到最小间隔。");
            }
            s.db.execute("UPDATE usage SET windows_used=windows_used+1,last_started_ms=? WHERE grant_id=? AND chat_id=?",params![now,id,self.chat])?;
            s.db.execute("INSERT INTO runs(run_id,grant_id,account_key,chat_id,status,started_ms) VALUES (?,?,?,?,'running',?)",
                params![self.id,id,self.account,self.chat,now])?;
            Ok(())
        })
    }
    fn charge(&mut self, service: &mut Service) -> Result<()> {
        self.charge_request(service, "running")
    }
    fn reuse_completed(&mut self, service: &Service) -> Result<Option<i64>> {
        let last = service.db.query_row(
            "SELECT run_id,requests,status,started_ms FROM runs WHERE grant_id=? AND chat_id=? AND account_key=? ORDER BY started_ms DESC,rowid DESC LIMIT 1",
            params![self.grant_id(),self.chat,self.account],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?))
        ).optional()?;
        if let Some((id, requests, status, at)) = last
            && status == "complete"
            && (0..n(&self.grant["maxRequestsPerWindow"])).contains(&requests)
        {
            self.id = id;
            self.requests = requests;
            return Ok(Some(at));
        }
        Ok(None)
    }
    fn charge_request(&mut self, service: &mut Service, status: &str) -> Result<()> {
        self.allowed(service)?;
        if self.requests >= n(&self.grant["maxRequestsPerWindow"])
            || self.received >= n(&self.grant["maxMessagesPerWindow"])
        {
            return Err(safe_error("permission"));
        }
        service.inbox_atomic(|service| {
            if service.db.execute(
                "UPDATE usage SET requests_used=requests_used+1 WHERE grant_id=? AND chat_id=?",
                params![self.grant_id(), self.chat],
            )? != 1
                || service.db.execute(
                    "UPDATE runs SET requests=requests+1 WHERE run_id=? AND status=? AND requests=?",
                    params![self.id,status,self.requests],
                )? != 1
            {
                return Err(safe_error("storage"));
            }
            Ok(())
        })?;
        self.requests += 1;
        Ok(())
    }
    fn fetch(
        &mut self,
        service: &mut Service,
        start: i64,
        end: i64,
        pages: &pagination::Pages,
    ) -> Result<V> {
        self.charge(service)?;
        let max_messages = n(&self.grant["maxMessagesPerWindow"]);
        let size = (max_messages - self.received).min(50);
        let mut args = if let Some(thread) = pages.threads.current() {
            json!({"chatId":self.chat,"threadId":thread,"pageSize":size})
        } else {
            json!({"chatId":self.chat,"startTimeSec":start,"endTimeSec":end,"pageSize":size})
        };
        if !pages.token.is_null() {
            args["pageToken"] = pages.token.clone();
        }
        let r = service.feishu("listMessages", &args)?;
        if yes(&r["ok"]) {
            let page = &r["data"];
            let Some(rows) = page["items"].as_array() else {
                return Err(safe_error("protocol"));
            };
            self.received += rows.len() as i64;
            service.db.execute(
                "UPDATE runs SET messages=? WHERE run_id=?",
                params![self.received, self.id],
            )?;
            if self.received > max_messages {
                return Err(safe_error("permission"));
            }
        }
        self.allowed(service)?;
        Ok(r)
    }
    // A user-requested repair starts from an already known message. Only the
    // stored Feishu edge, never a caller-supplied target, can select a quote.
    fn restore_target(&self, service: &Service, mid: &V) -> Result<RestoreTarget> {
        if !platform_id(mid, "om_") || !stable_id(mid) {
            return Err(safe_error("validation"));
        }
        let store = service.current_store()?;
        let chat = store
            .chat(self.chat)?
            .ok_or_else(|| safe_error("permission"))?;
        let old = store
            .stored_message(self.chat, s(mid))?
            .ok_or_else(|| safe_error("permission"))?;
        let time = n(&old["createTimeMs"]);
        let start = n(&chat["historyStartSec"]).max(n(&self.grant["earliestReadSec"]));
        if old["chatId"] != self.chat
            || old["messageId"] != *mid
            || time < start.saturating_mul(1000)
            || time > service.now()
            || yes(&self.grant["automatic"]) && time <= n(&self.grant["approvedAtMs"])
        {
            return Err(safe_error("permission"));
        }
        if display::can_restore_details(&old, &store.owner, &service.contact_names()?) {
            return Ok(RestoreTarget::Details(old));
        }
        if let Some(id) = quotes::parent(&old)
            && !store.known_message(id)?
        {
            return Ok(RestoreTarget::Quote(old));
        }
        Err(safe_error("permission"))
    }
    fn restore(&mut self, service: &mut Service, target: RestoreTarget) -> Result<()> {
        self.allowed(service)?;
        service.assert_current_binding()?;
        let mut old = match target {
            RestoreTarget::Details(old) => old,
            RestoreTarget::Quote(old) => {
                let start = service
                    .current_store()?
                    .chat(self.chat)?
                    .ok_or_else(|| safe_error("permission"))?;
                let since = n(&start["historyStartSec"]).max(n(&self.grant["earliestReadSec"]));
                let Some(q) = self.fetch_quote(service, &old, since)? else {
                    return fail("permission", "飞书未返回当前读取范围内的引用原文。");
                };
                let store = service.current_store()?;
                let tx = store.db.unchecked_transaction()?;
                if store.cache_quote(self.chat, &q)? {
                    store.count_additions(service.now(), 0, 1)?;
                }
                tx.commit()?;
                service.db.execute(
                    "UPDATE runs SET status='complete',completed_ms=? WHERE run_id=?",
                    params![service.now(), self.id],
                )?;
                return Ok(());
            }
        };
        self.charge(service)?;
        let r = service.feishu("getMessage", &json!({"messageId":old["messageId"]}))?;
        self.allowed(service)?;
        if !yes(&r["ok"]) {
            return Err(safe_error(s(&r["kind"])));
        }
        let m = &r["data"]["message"];
        store::validate_message(m, self.chat)?;
        if r["identity"] != "user"
            || m["messageId"] != old["messageId"]
            || !crate::topic::same(m, &old)
            || m["parentId"] != old["parentId"]
            || m["msgType"] != old["msgType"]
            || m["createTimeMs"] != old["createTimeMs"]
            || m["sender"]["id"] != old["sender"]["id"]
            || m["sender"]["type"] != old["sender"]["type"]
            || m["text"] != old["text"]
            || yes(&m["deleted"])
            || yes(&m["bodyDeleted"])
        {
            return Err(safe_error("protocol"));
        }
        if display::missing_details(m) {
            return fail("unsupported", "飞书未返回可展示的消息内容。");
        }
        let had_body = data::has_body(&old);
        for field in ["richText", "mentionRefs", "imageKeys", "cloudLinks"] {
            if let Some(value) = m.get(field) {
                old[field] = value.clone();
            }
        }
        let store = service.current_store()?;
        let tx = store.db.unchecked_transaction()?;
        if store.db.execute("UPDATE messages SET message_json=? WHERE account_key=? AND chat_id=? AND message_id=?
            AND NOT coalesce(json_extract(message_json,'$.bodyDeleted'),0) AND NOT coalesce(json_extract(message_json,'$.deleted'),0)",
            params![old.to_string(),self.account,self.chat,s(&old["messageId"])])? != 1 {
            return Err(safe_error("storage"));
        }
        if !had_body && data::has_body(&old) {
            store.count_additions(service.now(), 0, 1)?;
        }
        tx.commit()?;
        service.db.execute(
            "UPDATE runs SET status='complete',messages=1,completed_ms=? WHERE run_id=?",
            params![service.now(), self.id],
        )?;
        Ok(())
    }
    fn poll(&mut self, service: &mut Service) -> Result<()> {
        let chat = self.chat;
        let automatic = yes(&self.grant["automatic"]);
        self.allowed(service)?;
        service.assert_current_binding()?;
        self.allowed(service)?;
        let view = service
            .chats()?
            .into_iter()
            .find(|item| item["chatId"] == chat)
            .ok_or_else(|| safe_error("permission"))?;
        let (history, checkpoint, baseline) =
            service
                .current_store()?
                .open_window(&view, &self.grant, service.now())?;
        let start = if baseline {
            history
        } else {
            history.max(checkpoint.saturating_sub(2))
        };
        let end = service.now().min(read_deadline(&self.grant)) / 1000;
        if end < checkpoint || start > end {
            return fail("validation", "读取时间范围无效。");
        }
        let (end, mut pages) = self.begin_pages(service, start, end, checkpoint)?;
        let max_requests = n(&self.grant["maxRequestsPerWindow"]);
        while self.requests < max_requests {
            let mut result = self.fetch(service, start, end, &pages)?;
            let delay = result["retryAfterMs"].as_f64().unwrap_or(0.);
            if !yes(&result["ok"])
                && matches!(s(&result["kind"]), "network" | "rate_limit")
                && delay <= 1_000.
                && self.requests < max_requests
            {
                pages.retries += 1;
                let wait = Duration::from_millis(delay.ceil().max(100.) as u64);
                let until = Instant::now() + wait;
                while Instant::now() < until {
                    if service.cancelled() {
                        return Err(safe_error("process"));
                    }
                    std::thread::sleep(
                        until
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(20)),
                    );
                }
                result = self.fetch(service, start, end, &pages)?;
            }
            if self.collect_page(service, &view, &mut pages, &result, history, end)? {
                let mut messages: Vec<_> = pages.by_id.into_values().collect();
                messages.sort_by(|a, b| {
                    n(&a["createTimeMs"])
                        .cmp(&n(&b["createTimeMs"]))
                        .then_with(|| s(&a["messageId"]).cmp(s(&b["messageId"])))
                });
                let quotes = self.fetch_quotes(service, &messages, history)?;
                if pages.threads.lookup_mode {
                    self.refresh_group_mode(service, &view, &messages)?;
                }
                let mut summary = json!({"baseline":baseline,"startTimeSec":start,"endTimeSec":end,
                    "requestCount":pages.requests + self.requests,"pageCount":pages.threads.page_count,
                    "retryCount":pages.retries,"duplicateCount":pages.duplicates,"insertedCount":0,
                    "observedLatencyMs":[],"startedAtMs":pages.started_ms,"completedAtMs":null});
                if !pages.threads.checked.is_empty() {
                    summary["threads"] = json!(pages.threads.checked);
                }
                self.allowed(service)?;
                let fresh = service.current_store()?.commit_window(
                    chat,
                    (&messages, &quotes),
                    end,
                    baseline,
                    &mut summary,
                    service.now(),
                )?;
                self.inserted |= !fresh.is_empty();
                service.db.execute(
                    "UPDATE runs SET status='complete',completed_ms=? WHERE run_id=?",
                    params![service.now(), self.id],
                )?;
                if !fresh.is_empty()
                    || n(&summary["mentionsReady"]) > 0
                    || yes(&summary["threadAttached"])
                {
                    if !baseline && !fresh.is_empty() {
                        service.new_activity(&self.grant, &view, &fresh)?;
                    }
                    if service.agent_ingest(chat)? && automatic {
                        self.inserted = true;
                        service.agent_kick();
                    }
                }
                // Reactions can change without a new message or a new unread
                // count. A changed draft is a real revision, even on an idle read.
                if service.sync_reply_reactions(chat, &self.grant)? {
                    self.inserted = true;
                    service.agent_kick();
                }
                return Ok(());
            }
            if self.requests == max_requests
                || self.received == n(&self.grant["maxMessagesPerWindow"])
            {
                if !continuous_inbox(&self.grant) {
                    return Err(safe_error("permission"));
                }
                return self.defer_pages(service, pages, start, end, checkpoint);
            }
        }
        Err(safe_error("protocol"))
    }
}

impl Service {
    fn new_activity(&mut self, grant: &V, view: &V, fresh: &HashSet<String>) -> Result<()> {
        let chat = s(&view["chatId"]);
        let account = self.active_key()?;
        let messages = self.list_messages(chat, None)?;
        if messages
            .iter()
            .any(|m| fresh.contains(s(&m["messageId"])) && m["source"] == "self_unattributed")
        {
            self.learning_collect(chat, s(&grant["grantId"]), &messages, fresh)?;
        }
        let mut latest = None;
        let mut peer = 0;
        let mut incoming = Vec::new();
        for m in messages.iter().filter(|m| {
            fresh.contains(s(&m["messageId"]))
                && m["source"] != "system"
                && !yes(&m["deleted"])
                && !yes(&m["bodyDeleted"])
        }) {
            let at = n(&m["createTimeMs"]);
            latest = Some(at.max(latest.unwrap_or_else(|| n(&view["lastMessageAtMs"]))));
            if m["source"] == "peer" {
                peer = peer.max(at);
                incoming.push((s(&m["messageId"]).to_owned(), at));
            }
        }
        if let Some(latest) = latest {
            let previous = &view["activity"];
            // A late or same-millisecond arrival also invalidates an in-flight
            // read acknowledgement. Older installations have no unread counter.
            let activity = if !incoming.is_empty() {
                if previous["kind"] == "message" {
                    peer = peer.max(n(&previous["atMs"]));
                }
                json!({"kind":"message","id":self.id(),"atMs":peer,
                    "unreadCount":n(&previous["unreadCount"]).saturating_add(incoming.len() as i64)})
            } else {
                previous.clone()
            };
            self.atomic(|| {
                self.track_unread(&account, chat, &incoming)?;
                self.db.execute(
                    "UPDATE discovered SET chat_json=json_set(chat_json,'$.lastMessageAtMs',?,'$.activity',json(?))
                     WHERE account_key=? AND chat_id=?",
                    params![latest, activity.to_string(), account, chat],
                )?;
                Ok(())
            })?;
            // Persist reminders before waiting on the network. Reconcile
            // before publishing the window, without filtering agent inputs.
            if continuous_inbox(grant) && !yes(&view["muted"]) {
                // A multi-window catch-up must not fan out into an unbounded
                // burst of status lookups. Directory refresh rotates the rest.
                let limit = n(&grant["maxMessagesPerWindow"]) as usize;
                if incoming.len() > limit {
                    incoming.sort_by_key(|(_, at)| *at);
                }
                let recent = &incoming[incoming.len().saturating_sub(limit)..];
                for page in recent.chunks(unread::BATCH) {
                    let batch: Vec<_> = page.iter().map(|(id, _)| (view, id.as_str())).collect();
                    self.reconcile_unread(grant, &account, &batch)?;
                }
            }
        }
        Ok(())
    }
}

impl Service {
    pub(crate) fn read_window(&mut self, grant: &str, chat: &str) -> Result<()> {
        self.run_window(grant, chat, None)
    }
    pub(super) fn run_window(
        &mut self,
        grant: &str,
        chat: &str,
        restore: Option<&V>,
    ) -> Result<()> {
        if !stable_id(&json!(grant)) || !platform_id(&json!(chat), "oc_") {
            return fail("validation", "读取目标无效。");
        }
        if self.inbox.reading {
            return fail("conflict", "已有读取窗口进行中。");
        }
        let mut window = Window {
            grant: self.grant_for(grant, chat)?,
            account: self.active_key()?,
            epoch: self.epoch,
            id: self.id(),
            chat,
            requests: 0,
            received: 0,
            inserted: false,
        };
        let target = restore
            .map(|mid| window.restore_target(self, mid))
            .transpose()?;
        window.reserve(self)?;
        let continuous = restore.is_none() && continuous_inbox(&window.grant);
        self.inbox.reading = true;
        let started = if continuous {
            self.publish_read_progress(Self::changed)
        } else {
            self.changed()
        };
        let result = started.and_then(|_| match target {
            Some(old) => window.restore(self, old),
            None => window.poll(self),
        });
        self.inbox.reading = false;
        if let Err(ref error) = result {
            self.db.execute("UPDATE runs SET status=?,completed_ms=?,error_kind=? WHERE run_id=? AND status='running'",
                params![if self.cancelled() || self.epoch!=window.epoch {"cancelled"}else{"failed"},self.now(),error.kind,window.id])?;
        }
        let interrupted = self.cancelled() && result.as_ref().is_err_and(|e| e.kind == "process");
        if continuous && !window.inserted && (result.is_ok() || interrupted) {
            self.publish_read_progress(Self::progress)?;
        } else {
            self.progress()?;
        }
        result
    }
}
