use super::*;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Monitor {
    grant: String,
    recent: Vec<String>,
    priority: Vec<String>,
    pub(super) pending: VecDeque<poll::Pending>,
    pub(super) mentions: Option<poll::MentionScan>,
    token: V,
    last_discovery: Option<i64>,
    last_read: Option<i64>,
    last_chat: Option<String>,
    pub(super) unread_cursor: Option<i64>,
    pub(super) status_retry_at: i64,
    error: Option<&'static str>,
    turn: u8,
    due: Option<i64>,
}
impl Monitor {
    pub(super) fn new(grant: &str) -> Self {
        Self {
            grant: grant.to_owned(),
            ..Default::default()
        }
    }
    pub(super) fn rank(&mut self, records: &[V]) {
        let ids: Vec<_> = records
            .iter()
            .filter(|c| {
                yes(&c["selected"])
                    && c["readMode"] == "inherit"
                    && !yes(&c["paused"])
                    && c["decision"] == "allowed"
            })
            .map(|c| s(&c["chatId"]).to_owned())
            .collect();
        let mut priority = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if self.recent.is_empty() && i < 3
                || !self.recent.is_empty()
                    && (i == 0
                        || self
                            .recent
                            .iter()
                            .position(|v| v == id)
                            .is_none_or(|j| j > i))
            {
                priority.push(id.clone());
            }
        }
        // The previous queue is already unique. Keep the original insertion
        // order when a newly active conversation was already queued.
        let mut seen = HashSet::new();
        self.priority = priority
            .into_iter()
            .chain(self.priority.drain(..))
            .take(60)
            .filter(|id| seen.insert(id.clone()))
            .collect();
        self.recent = ids;
    }
    pub(super) fn prioritize(&mut self, chat: &str) {
        self.priority.retain(|id| id != chat);
        self.priority.insert(0, chat.to_owned());
        self.priority.truncate(60);
    }
    pub(super) fn choose(&mut self, chats: &[V], due: &HashSet<&str>) -> Option<String> {
        if due.is_empty() || chats.is_empty() {
            return None;
        }
        // Rotate unfinished reads with recently active chats. Keep every
        // third turn for the directory, even with a long backlog.
        let pending = || {
            self.pending
                .iter()
                .find(|p| due.contains(p.chat.as_str()))
                .map(|p| &p.chat)
        };
        let recent = || self.priority.iter().find(|id| due.contains(id.as_str()));
        let mut selected = match self.turn {
            0 => pending().or_else(recent),
            1 => recent().or_else(pending),
            _ => None,
        }
        .cloned();
        self.turn = (self.turn + 1) % 3;
        if selected.is_none() {
            let start = chats
                .iter()
                .position(|c| Some(s(&c["chatId"])) == self.last_chat.as_deref())
                .map_or(0, |i| i + 1);
            for offset in 0..chats.len() {
                let id = s(&chats[(start + offset) % chats.len()]["chatId"]);
                if due.contains(id) {
                    selected = Some(id.to_owned());
                    self.last_chat = selected.clone();
                    break;
                }
            }
        }
        if let Some(id) = &selected {
            self.priority.retain(|p| p != id);
        }
        selected
    }
}
impl Service {
    pub(crate) fn inbox_view(&self, grants: &[V]) -> Result<V> {
        let m = &self.inbox.monitor;
        if !grants
            .iter()
            .find(|v| yes(&v["automatic"]) && v["decision"] == "allowed")
            .is_some_and(|g| g["grantId"] == m.grant)
        {
            return Ok(V::Null);
        }
        let mut view = json!({"recentIds":m.recent,"lastReadMs":m.last_read,"lastDiscoveryMs":m.last_discovery,"error":m.error});
        if !m.token.is_null() {
            view["nextPageToken"] = m.token.clone();
        }
        Ok(view)
    }
    pub(crate) fn inbox_cancel(&mut self) {
        // An interrupted read may have a queued stop. Its handoff remains
        // valid until a non-bookkeeping revision or a new grant supersedes it.
        self.inbox.monitor.due = None;
        self.inbox.monitor.pending.clear();
        self.reset_mention_scan();
        self.inbox.mention_schedule = Default::default();
    }
    pub(super) fn current_inbox(&self) -> Result<Option<V>> {
        if self.cancelled()
            || self.initializing
            || self.maintenance
            || self.paused
            || self.sleeping
            || !self.verified_connection()
        {
            return Ok(None);
        }
        let grant = self.global_read()?;
        Ok((yes(&grant["automatic"])
            && !yes(&grant["collectionPaused"])
            && read_deadline(&grant) > self.now())
        .then_some(grant))
    }
    pub(crate) fn inbox_tick(&mut self) -> Result<()> {
        if self.inbox.reading || self.inbox.monitor.due.is_some_and(|at| at > self.now()) {
            return Ok(());
        }
        let Some(g) = self.current_inbox()? else {
            self.inbox_cancel();
            return Ok(());
        };
        let id = s(&g["grantId"]);
        if self.inbox.monitor.grant != id {
            self.inbox.idle_read = None;
            self.inbox.monitor = Monitor::new(id);
        }
        if self.inbox.monitor.due.is_none() {
            self.inbox.monitor.due = Some(self.now() + 1500);
            return Ok(());
        }
        let epoch = self.epoch;
        let result = self.inbox_cycle(&g);
        if self.epoch != epoch || self.current_inbox()?.is_none_or(|v| v["grantId"] != id) {
            self.inbox_cancel();
            return Ok(());
        }
        let delay = match result {
            Ok(ms) => ms,
            Err(e) => {
                self.inbox.monitor.error = Some(match e.kind.as_str() {
                    "rate_limit" => "飞书限流，稍后自动重试",
                    "permission" => "部分会话暂时无法读取",
                    _ => "收信暂时中断，稍后自动重试",
                });
                self.changed()?;
                if e.kind == "rate_limit" {
                    60_000
                } else {
                    10_000
                }
            }
        };
        self.inbox.monitor.due = Some(self.now() + delay);
        Ok(())
    }
    fn inbox_cycle(&mut self, g: &V) -> Result<i64> {
        let id = s(&g["grantId"]);
        let refresh = self
            .inbox
            .monitor
            .last_discovery
            .is_none_or(|at| self.now() - at >= 30_000);
        if refresh {
            let value = self.discover(&json!({"chatType":"all","recent":true}))?;
            if self.current_inbox()?.is_none_or(|v| v["grantId"] != id) {
                return Ok(3000);
            }
            let page = &value["page"];
            self.inbox.monitor.rank(items(&page["items"]));
            self.inbox.monitor.token = if yes(&page["hasMore"]) {
                page["nextPageToken"].clone()
            } else {
                V::Null
            };
            self.inbox.monitor.last_discovery = Some(self.now());
            self.inbox.monitor.error = None;
        }
        let chats: Vec<_> = self
            .chats()?
            .into_iter()
            .filter(|c| {
                yes(&c["selected"])
                    && c["readMode"] == "inherit"
                    && !yes(&c["paused"])
                    && c["decision"] == "allowed"
                    && yes(&c["actions"]["read_context"])
            })
            .collect();
        if !self.inbox.monitor.pending.is_empty() {
            // A per-chat grant can expire between windows without a stop.
            let allowed: HashSet<_> = chats
                .iter()
                .filter(|c| self.has_message_scope(c))
                .map(|c| s(&c["chatId"]))
                .collect();
            self.inbox
                .monitor
                .pending
                .retain(|p| allowed.contains(p.chat.as_str()));
        }
        if refresh {
            // Discovery has just verified the user binding. Reconcile even
            // when no individual chat is due for a new history window.
            let before = self.db.total_changes();
            self.refresh_unread(g, &chats)?;
            // A queued stop owns the revision visible when it interrupted
            // the lookup. Discard the cancelled cycle without advancing it.
            if self.current_inbox()?.as_ref() != Some(g) {
                return Ok(3000);
            }
            if continuous_inbox(g) && self.db.total_changes() == before {
                self.publish_read_progress(Self::changed)?;
            } else {
                self.changed()?;
            }
        }
        if self.now() < n(&g["approvedAtMs"]).saturating_add(1000) {
            return Ok(3000);
        }
        let usage = self
            .db
            .prepare("SELECT chat_id,windows_used,last_started_ms FROM usage WHERE grant_id=?")?
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?),
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        let now = self.now();
        let due = chats
            .iter()
            .map(|c| s(&c["chatId"]))
            .filter(|id| {
                let (used, last) = usage.get(*id).copied().unwrap_or_default();
                has_read_window(g, used)
                    && last.is_none_or(|time| now.saturating_sub(time) >= n(&g["minIntervalMs"]))
            })
            .collect();
        let Some(chat) = self.inbox.monitor.choose(&chats, &due) else {
            return Ok(5000);
        };
        if self.current_inbox()?.is_none_or(|v| v["grantId"] != id) {
            return Ok(3000);
        }
        self.read_window(id, &chat)?;
        if self.current_inbox()?.is_some_and(|v| v["grantId"] == id) {
            self.inbox.monitor.last_read = Some(self.now());
            self.inbox.monitor.error = None;
            if continuous_inbox(g) {
                self.publish_read_progress(Self::changed)?;
            } else {
                self.changed()?;
            }
        }
        Ok(3000)
    }
}
