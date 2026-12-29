//! Search supplies candidate IDs only. Verify every new result against the
//! active user and the exact group batch before touching the ordinary inbox.
//! This opt-in path has a separate request budget and never moves a chat's
//! history checkpoint or a thread's last completed page chain.
use super::*;
use std::collections::VecDeque;

const GROUPS: usize = 10;
const PAGE_SIZE: usize = 50;
const REQUESTS: usize = 4;
const OVERLAP_SEC: i64 = 10 * 60;

// Page tokens and unverified IDs live only for the exact frozen query in
// this monitor. After restart, reissue the last incomplete interval.
pub(in crate::inbox) struct Scan {
    account: String,
    epoch: u64,
    grant: V,
    enabled: i64,
    start: i64,
    end: i64,
    groups: VecDeque<(String, i64)>,
    pending: VecDeque<String>,
    token: V,
    tokens: HashSet<String>,
    last_page: bool,
    failed: Option<Error>,
}

fn read_error(r: &V) -> Error {
    if r["kind"] == "business" {
        Error::new("business", "飞书未返回本次消息读取结果。")
    } else {
        safe_error(r["kind"].as_str().unwrap_or("protocol"))
    }
}

impl Scan {
    fn batch(&self) -> impl Iterator<Item = &String> {
        self.groups.iter().take(GROUPS).map(|(id, _)| id)
    }

    fn check(&self, service: &Service) -> Result<()> {
        if service.cancelled()
            || self.epoch != service.epoch
            || self.account != service.active_key()?
        {
            return Err(safe_error("process"));
        }
        if !service.has_scope(feishu::MESSAGE_SEARCH)
            || service.current_inbox()?.as_ref() != Some(&self.grant)
            || service.now() / 1000 < self.end
        {
            return Err(safe_error("permission"));
        }
        // A policy edit advances the service epoch. Expiry alone can occur
        // during an RPC, so recheck the ten live deadlines at both ends.
        if self
            .groups
            .iter()
            .take(GROUPS)
            .any(|(_, until)| service.now() >= *until)
        {
            return Err(safe_error("permission"));
        }
        Ok(())
    }

    fn search(&mut self, service: &mut Service) -> Result<()> {
        self.check(service)?;
        let mut args = json!({"chatIds":self.batch().collect::<Vec<_>>(),
            "startTimeSec":self.start,"endTimeSec":self.end,"pageSize":PAGE_SIZE});
        if self.token.is_string() {
            args["pageToken"] = self.token.take();
        }
        let r = service.feishu("searchMentions", &args)?;
        self.check(service)?;
        if !yes(&r["ok"]) {
            return Err(read_error(&r));
        }
        let page = &r["data"];
        let Some(ids) = page["items"].as_array() else {
            return Err(safe_error("protocol"));
        };
        if r["identity"] != "user"
            || !page["hasMore"].is_boolean()
            || ids.len() > PAGE_SIZE
            || ids
                .iter()
                .any(|id| !platform_id(id, "om_") || !stable_id(id))
        {
            return Err(safe_error("protocol"));
        }
        self.last_page = !yes(&page["hasMore"]);
        if !self.last_page {
            let token = s(&page["nextPageToken"]);
            if token.is_empty()
                || token.encode_utf16().count() > 8192
                || self.tokens.len() >= 4096
                || !self.tokens.insert(sha256(token))
            {
                return Err(safe_error("protocol"));
            }
            self.token = json!(token);
        }
        let mut seen = HashSet::new();
        self.pending.extend(
            ids.iter()
                .map(s)
                .filter(|id| seen.insert(*id))
                .map(str::to_owned),
        );
        Ok(())
    }

    fn collect(&self, service: &mut Service, mid: &str, requests: &mut usize) -> Result<()> {
        self.check(service)?;
        *requests += 1;
        let r = service.feishu("getMessage", &json!({"messageId":mid}))?;
        self.check(service)?;
        if !yes(&r["ok"]) {
            if matches!(s(&r["kind"]), "business" | "permission")
                && (r["code"] == 230073 || r["code"] == "230073")
            {
                return Ok(());
            }
            return Err(read_error(&r));
        }
        let mut message = r["data"]["message"].clone();
        let chat = s(&message["chatId"]).to_owned();
        if r["identity"] != "user"
            || message["messageId"] != mid
            || !self.batch().any(|id| id == &chat)
        {
            return Err(safe_error("protocol"));
        }
        store::validate_message(&message, &chat)?;
        let view = service
            .chats()?
            .into_iter()
            .find(|c| c["chatId"] == chat)
            .ok_or_else(|| safe_error("permission"))?;
        let owner = &service.current_store()?.owner;
        let since = service
            .local_read_start_ms(&view, &self.grant)?
            .max(retention::cutoff(service.now()));
        if !integer(
            &message["createTimeMs"],
            since
                .max(self.enabled.saturating_add(1))
                .max(self.start.saturating_mul(1000)),
            self.end.saturating_mul(1000),
        ) || yes(&message["deleted"])
            || yes(&message["bodyDeleted"])
            || message["msgType"] == "system"
            || message["sender"]["id"] == *owner
            || !items(&message["mentionOpenIds"])
                .iter()
                .any(|id| id == owner)
        {
            return Ok(());
        }
        if (!message["threadId"].is_null() || topic::required(&view))
            && !topic::valid(&message["threadId"])
        {
            return Err(safe_error("protocol"));
        }

        // The direct parent is optional. Leave all other replies to the
        // regular window, including its paging, retention and grant checks.
        let mut quotes = Vec::new();
        let mut throttled = false;
        if let Some(parent) = quotes::parent(&message)
            && !service.current_store()?.known_message(parent)?
            && *requests < REQUESTS
        {
            *requests += 1;
            let r = service.feishu("getMessage", &json!({"messageId":parent}));
            self.check(service)?;
            throttled = match &r {
                Ok(r) => r["kind"] == "rate_limit",
                Err(e) => e.kind == "rate_limit",
            };
            if let Ok(r) = r
                && let Some(quote) = quotes_read::verified_quote(
                    &r,
                    &message,
                    since.max(retention::cutoff(service.now())),
                )
            {
                quotes.push(quote);
            }
        }
        if n(&message["createTimeMs"]) < retention::cutoff(service.now()) {
            return Ok(());
        }
        if service.grant_for(s(&self.grant["grantId"]), &chat)? != self.grant {
            return Err(safe_error("permission"));
        }
        message["mentionBackfill"] = json!(true);
        message["mentionEnabledAtMs"] = json!(self.enabled);
        // Search cannot tell us whether the owner has already answered.
        // A normal history window, not another search, clears this marker.
        message["mentionAwaitingHistory"] = json!(true);
        let store = service.current_store()?;
        let (_, checkpoint, _) = store.open_window(&view, &self.grant, service.now())?;
        let fresh = store.commit_window(
            &chat,
            (&[message], &quotes),
            checkpoint,
            false,
            &mut json!({"mentionBackfill":true,"insertedCount":0}),
            service.now(),
        )?;
        if !fresh.is_empty() {
            service.inbox.monitor.prioritize(&chat);
            service.new_activity(&self.grant, &view, &fresh)?;
            if service.agent_ingest(&chat)? {
                service.agent_kick();
            }
            service.progress()?;
        }
        // A rate limit on optional context must not lose the verified hit
        // or cause another lookup before the scheduler's backoff.
        if throttled {
            return Err(safe_error("rate_limit"));
        }
        Ok(())
    }

    // Isolate a bad candidate or page chain without certifying that the
    // interval was covered. Health, cancellation and throttle errors still
    // stop immediately. A subsequent cycle retries from the durable bound.
    fn incomplete(&mut self, service: &Service, error: Error) -> Result<()> {
        self.check(service)?;
        if !matches!(error.kind.as_str(), "business" | "permission" | "protocol") {
            return Err(error);
        }
        self.failed.get_or_insert(error);
        Ok(())
    }

    fn step(&mut self, service: &mut Service) -> Result<bool> {
        let mut requests = 0;
        while !self.groups.is_empty() {
            if let Some(id) = self.pending.front() {
                // A regular read can finish between two slices of this scan.
                if !service.current_store()?.skip_reply_lookup(id)? {
                    if requests == REQUESTS {
                        return Ok(false);
                    }
                    if let Err(error) = self.collect(service, id, &mut requests) {
                        self.incomplete(service, error)?;
                    }
                }
                self.pending.pop_front();
            } else if self.last_page {
                self.groups.drain(..GROUPS.min(self.groups.len()));
                self.tokens.clear();
                self.last_page = false;
                self.token = V::Null;
            } else if requests < REQUESTS {
                requests += 1;
                if let Err(error) = self.search(service) {
                    self.incomplete(service, error)?;
                    self.last_page = true;
                }
            } else {
                return Ok(false);
            }
        }
        self.check(service)?;
        self.failed.take().map_or(Ok(true), Err)
    }
}

impl Service {
    pub(in crate::inbox) fn mention_chat_allowed(&self, c: &V) -> bool {
        c["chatType"] == "group"
            && c["readMode"] == "inherit"
            && yes(&c["selectable"])
            && yes(&c["selected"])
            && !yes(&c["paused"])
            && c["decision"] == "allowed"
            && yes(&c["actions"]["read_context"])
            && self.has_message_scope(c)
            && platform_id(&c["chatId"], "oc_")
            && stable_id(&c["chatId"])
    }

    pub(in crate::inbox) fn mention_groups(&self) -> Result<Vec<(String, i64)>> {
        // chats() is ordered by chat ID. Global collection never borrows a
        // finite, separately approved manual history grant.
        Ok(self
            .chats()?
            .into_iter()
            .filter(|c| self.mention_chat_allowed(c))
            .map(|c| {
                (
                    s(&c["chatId"]).to_owned(),
                    c["expiresAtMs"].as_i64().unwrap_or(i64::MAX),
                )
            })
            .collect())
    }

    pub(crate) fn reset_mention_scan(&mut self) {
        self.inbox.monitor.mentions = None;
    }

    pub(in crate::inbox) fn collect_mention_slice(
        &mut self,
        enabled_at_ms: i64,
        groups: Vec<(String, i64)>,
    ) -> Result<bool> {
        if self.inbox.reading {
            return Ok(false);
        }
        let pending = self.inbox.monitor.mentions.take();
        if enabled_at_ms <= 0
            || enabled_at_ms > self.now()
            || !self.has_scope(feishu::MESSAGE_SEARCH)
        {
            return Err(safe_error("permission"));
        }
        let grant = self
            .current_inbox()?
            .filter(continuous_inbox)
            .ok_or_else(|| safe_error("permission"))?;
        let account = self.active_key()?;
        let key = format!("chatBaseline:{account}:mentions");
        let mut scan = if let Some(scan) = pending.filter(|p| {
            p.account == account
                && p.epoch == self.epoch
                && p.grant == grant
                && p.enabled == enabled_at_ms
                && p.end.saturating_mul(1000) >= retention::cutoff(self.now())
                && p.groups
                    .iter()
                    .all(|entry| groups.binary_search(entry).is_ok())
        }) {
            scan
        } else {
            let saved = self.get(&key, V::Null)?;
            let end = self.now() / 1000;
            let mut start = enabled_at_ms
                .max(n(&grant["approvedAtMs"]))
                .max(retention::cutoff(self.now()))
                / 1000;
            start = start.max(n(&grant["earliestReadSec"]));
            if saved["grantId"] == grant["grantId"]
                && saved["enabledAtMs"] == enabled_at_ms
                && integer(&saved["throughSec"], 0, end)
            {
                start = start.max(n(&saved["throughSec"]).saturating_sub(OVERLAP_SEC));
            }
            if groups.is_empty() || start >= end {
                return Ok(true);
            }
            Scan {
                account,
                epoch: self.epoch,
                grant,
                enabled: enabled_at_ms,
                start,
                end,
                groups: groups.into(),
                pending: VecDeque::new(),
                token: V::Null,
                tokens: HashSet::new(),
                last_page: false,
                failed: None,
            }
        };
        self.assert_current_binding()?;
        if self.grant_for(s(&scan.grant["grantId"]), &scan.groups[0].0)? != scan.grant {
            return Err(safe_error("permission"));
        }
        if !scan.step(self)? {
            self.inbox.monitor.mentions = Some(scan);
            return Ok(false);
        }
        self.set(
            &key,
            &json!({"grantId":scan.grant["grantId"],"enabledAtMs":enabled_at_ms,
            "throughSec":scan.end}),
        )?;
        Ok(true)
    }
}
