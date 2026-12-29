//! Optional, account-local discovery of new direct mentions. This setting
//! cannot enable ordinary collection or grant access to any additional chat.
use super::*;

const INTERVAL_MS: i64 = 60_000;
const CONTINUE_MS: i64 = 5_000;

#[derive(Default)]
pub(super) struct Schedule {
    next_ms: i64,
    account: String,
    grant: String,
    error: Option<&'static str>,
}

fn key(account: &str) -> String {
    format!("mentionInbox:{account}")
}

impl Service {
    pub(super) fn configure_mentions(&mut self, p: &V) -> Result<()> {
        let Some(enabled) = p["enabled"].as_bool() else {
            return fail("validation", "请确认是否开启 @我专项收信。");
        };
        self.require_identity()?;
        let account = self.active_key()?;
        let setting = key(&account);
        let before = self.get(&setting, V::Null)?;
        if enabled == (n(&before["enabledAtMs"]) > 0) {
            return Ok(());
        }
        // Turning it back on starts a fresh interval, never a replay of the
        // time when the owner disabled this additional collection channel.
        let value = if enabled {
            json!({"enabledAtMs":self.now()})
        } else {
            V::Null
        };
        self.set(&setting, &value)?;
        self.reset_mention_scan();
        self.inbox.mention_schedule = Schedule::default();
        self.changed()
    }

    pub(crate) fn mention_inbox_view(&self, account: &str, chats: &[V], grants: &[V]) -> Result<V> {
        let settings = self.get(&key(account), V::Null)?;
        let enabled = n(&settings["enabledAtMs"]) > 0;
        let granted = self.has_scope(feishu::MESSAGE_SEARCH);
        let active = grants
            .iter()
            .find(|g| g["decision"] == "allowed" && continuous_inbox(g));
        let ids: Vec<_> = chats
            .iter()
            .filter(|c| active.is_some() && self.mention_chat_allowed(c))
            .map(|c| s(&c["chatId"]))
            .collect();
        let schedule = &self.inbox.mention_schedule;
        let grant = active.map_or("", |g| s(&g["grantId"]));
        let error = schedule
            .error
            .filter(|_| schedule.account == account && schedule.grant == grant);
        let status = if !enabled {
            "off"
        } else if !granted {
            "needs_authorization"
        } else if self.paused
            || self.sleeping
            || self.stopping
            || self.maintenance
            || active.is_some_and(|g| yes(&g["collectionPaused"]))
        {
            "paused"
        } else if ids.is_empty() {
            "empty"
        } else if error.is_some() {
            "error"
        } else if self.inbox.monitor.mentions.is_some() {
            "collecting"
        } else {
            "ready"
        };
        let last = settings["lastCheckMs"].as_i64().filter(|t| {
            settings["grantId"] == grant && *t >= n(&settings["enabledAtMs"]) && *t <= self.now()
        });
        Ok(
            json!({"enabled":enabled,"granted":granted,"chatIds":ids,"status":status,
            "lastCheckMs":last,"error":if status=="error" { error } else { None }}),
        )
    }

    // The regular inbox and its watermarks must keep moving even if the
    // optional endpoint fails or the search permission is withdrawn.
    pub(crate) fn mention_tick(&mut self) -> Result<()> {
        let now = self.now();
        if self.inbox.reading || self.inbox.mention_schedule.next_ms > now {
            return Ok(());
        }
        self.inbox.mention_schedule.next_ms = now.saturating_add(CONTINUE_MS);
        if !self.has_scope(feishu::MESSAGE_SEARCH) {
            self.reset_mention_scan();
            return Ok(());
        }
        let Some(grant) = self.current_inbox()?.filter(continuous_inbox) else {
            self.reset_mention_scan();
            return Ok(());
        };
        let account = self.active_key()?;
        let setting = key(&account);
        let mut settings = self.get(&setting, V::Null)?;
        let enabled = n(&settings["enabledAtMs"]);
        if enabled <= 0
            || enabled / 1000 >= now / 1000
            || n(&grant["approvedAtMs"]) / 1000 >= now / 1000
        {
            return Ok(());
        }
        let groups = self.mention_groups()?;
        if groups.is_empty() {
            self.reset_mention_scan();
            return Ok(());
        }
        let epoch = self.epoch;
        let grant_id = s(&grant["grantId"]);
        let was_collecting = self.inbox.monitor.mentions.is_some();
        let result = self.collect_mention_slice(enabled, groups);
        if epoch != self.epoch
            || self.cancelled()
            || self.active_key()? != account
            || self.current_inbox()?.as_ref() != Some(&grant)
            || !self.has_scope(feishu::MESSAGE_SEARCH)
        {
            self.reset_mention_scan();
            return Ok(());
        }
        let finish = self.now();
        let (delay, error) = match result {
            Ok(true) => {
                settings["lastCheckMs"] = json!(finish);
                settings["grantId"] = json!(grant_id);
                self.set(&setting, &settings)?;
                (INTERVAL_MS, None)
            }
            Ok(false) => (CONTINUE_MS, None),
            Err(e) => {
                self.reset_mention_scan();
                let message = match e.kind.as_str() {
                    "rate_limit" => "飞书暂时限流，下次检查会自动重试。",
                    "permission" => "无法检查部分群聊，请核对飞书读取权限。",
                    "auth" => "请检查当前飞书账号的登录状态。",
                    _ => "本次专项检查未完成，下次会从上次成功的位置继续。",
                };
                (INTERVAL_MS, Some(message))
            }
        };
        let changed =
            !was_collecting || delay == INTERVAL_MS || self.inbox.mention_schedule.error != error;
        self.inbox.mention_schedule = Schedule {
            next_ms: finish.saturating_add(delay),
            account,
            grant: grant_id.to_owned(),
            error,
        };
        if changed {
            self.publish_read_progress(Self::progress)?;
        }
        Ok(())
    }
}
