//! Personal to-dos never grant access to a chat or enqueue agent work.
//! Only the worker can restore prior values. A client supplies an opaque receipt.
use super::*;

pub(super) fn legacy_candidate(t: &V) -> bool {
    yes(&t["localOnly"])
        && !yes(&t["bodyDeleted"])
        && t["status"] == "waiting_information"
        && s(&t["businessKey"]).starts_with("local:")
        && t["source"]["type"] == "owner_gui"
        && t["topic"].is_string()
        && t["verb"].is_string()
        && t["extractionThread"].is_null()
        && t["extractionGeneration"].is_null()
        && n(&t["informationVersion"]) == 0
        && !s(&t["instruction"]).trim().is_empty()
}

fn reference(p: &V) -> bool {
    stable_id(&p["taskId"])
        && s(&p["version"]).len() == 64
        && s(&p["version"]).bytes().all(|b| b.is_ascii_hexdigit())
}

// Both the native IPC boundary and the worker validate this exact tagged union.
pub fn valid_local_task_change(p: &V) -> bool {
    let exact = |names: &[&str]| fields(p, names, &[]).is_ok();
    match s(&p["action"]) {
        "create" | "edit" => {
            let keys = [
                "action", "title", "note", "dueAtMs", "dueDay", "taskId", "version",
            ];
            (if p["action"] == "create" {
                exact(&keys[..5])
            } else {
                exact(&keys) && reference(p)
            }) && text(&p["title"], 240)
                && (p["note"] == "" || text(&p["note"], 4000))
                && (p["dueAtMs"].is_null() || integer(&p["dueAtMs"], 1, 253_402_300_799_999))
                && (p["dueDay"].is_null()
                    || p["dueAtMs"].is_null()
                        && s(&p["dueDay"]).len() == 10
                        && NaiveDate::parse_from_str(s(&p["dueDay"]), "%Y-%m-%d").is_ok())
        }
        "accept" | "dismissProgress" | "complete" | "remove" | "reopen" | "pause" | "resume" => {
            exact(&["action", "taskId", "version"]) && reference(p)
        }
        "review" => {
            let entries = items(&p["entries"]);
            exact(&["action", "entries"])
                && (1..=50).contains(&entries.len())
                && entries.iter().enumerate().all(|(i, e)| {
                    reference(e)
                        && !entries[..i].iter().any(|a| a["taskId"] == e["taskId"])
                        && match s(&e["choice"]) {
                            "remove" | "keep" => {
                                fields(e, &["taskId", "version", "choice"], &[]).is_ok()
                            }
                            "edit" => {
                                fields(e, &["taskId", "version", "choice", "title"], &[]).is_ok()
                                    && text(&e["title"], 240)
                            }
                            _ => false,
                        }
                })
        }
        "undo" => exact(&["action", "changeId"]) && stable_id(&p["changeId"]),
        _ => false,
    }
}

pub(super) fn set_participation(t: &mut V, kind: &str) {
    remove(t, &["beforeProgress"]);
    t["participation"] = json!(kind);
    t["reason"] = json!(match kind {
        "confirm" => "请核对是否需要跟进",
        "waiting" => "等待进展",
        "watch" => "等待结论",
        _ => "待跟进",
    });
}

// Removing the active state alone would make future direct replies look
// eligible for the older capture flow, including after a restart.
fn stop_participation(t: &mut V) {
    if t["participation"].is_string() {
        t["participationStopped"] = json!(true);
    }
    remove(t, &["participation", "beforeProgress"]);
}

// A manual rewrite makes the item a regular personal task. Keep the original
// conversation and its sources for review, but stop automatic updates.
pub(super) fn mark_edited(t: &mut V) {
    if !t["participation"].is_null() && t["status"] == "waiting_information" {
        t["reason"] = json!("待跟进");
    }
    stop_participation(t);
    remove(t, &["extractionGeneration", "extractionObject"]);
}

struct Row {
    id: String,
    before: Option<V>,
    after: String,
    closed: bool,
}

pub(super) struct Change {
    id: String,
    account: String,
    session: V,
    expires: i64,
    rows: Vec<Row>,
}
impl Change {
    pub(super) fn expired(&self, service: &Service) -> bool {
        service.now() >= self.expires || self.session != service.connection["sessionId"]
    }
}

impl Service {
    // Personal tasks are editable while paused or offline as well.
    pub(crate) fn expire_local_change(&mut self) {
        if self
            .agent
            .local_change
            .as_ref()
            .is_some_and(|change| change.expired(self))
        {
            self.agent.local_change = None;
        }
    }

    pub(super) fn bump_work_version(&self) {
        self.agent
            .work_version
            .set(self.agent.work_version.get().wrapping_add(1));
    }

    pub(super) fn present_task_sources(&self, t: &mut V) -> Result<()> {
        // IDs come exclusively from the stored task, including context selected
        // during extraction. Never substitute nearby unrelated conversation.
        let ids: Vec<_> = items(&t["source"]["messageIds"])
            .iter()
            .chain(items(&t["contextMessageIds"]))
            .filter(|id| stable_id(id))
            .take(74)
            .collect();
        if !ids.is_empty() && chat_id(&t["chatId"]) {
            let page = self.message_views(s(&t["chatId"]), Some(&json!(ids)), 0, ids.len())?;
            t["sourceMessages"] = json!(
                items(&page["messages"])
                    .iter()
                    .rev()
                    .filter(|m| t["threadId"].is_null() || topic::same(t, m))
                    .map(|m| {
                        let mut row = selected(
                            m,
                            &[
                                "messageId",
                                "chatId",
                                "threadId",
                                "threadTitle",
                                "source",
                                "createTimeMs",
                                "senderName",
                                "text",
                                "msgType",
                                "deleted",
                                "bodyDeleted",
                            ],
                        );
                        if t["localOnly"] == true
                            && m["msgType"] == "post"
                            && !yes(&m["deleted"])
                            && !yes(&m["bodyDeleted"])
                            && text(&m["richText"], 4000)
                        {
                            row["text"] = m["richText"].clone();
                        }
                        row
                    })
                    .collect::<Vec<_>>()
            );
        }
        Ok(())
    }

    pub(super) fn record_task_outcome(&self, t: &V) -> Result<()> {
        if chat_id(&t["chatId"]) {
            let pol = self.policy(s(&t["accountKey"]), s(&t["chatId"]))?;
            if !pol.is_null() {
                // Reopening already excludes this task from learning. Only a new
                // explicit completion may replace its pending sample and scope.
                if yes(&t["localOnly"]) {
                    self.clear_pending_outcome(s(&t["taskId"]), s(&t["accountKey"]))?;
                }
                self.learning_add(&pol, "outcome", s(&t["taskId"]), self.now(), None)?;
            }
        }
        Ok(())
    }

    fn clear_pending_outcome(&self, id: &str, account: &str) -> Result<()> {
        self.db.execute("DELETE FROM agent_samples WHERE account_key=? AND source='outcome' AND ref=? AND status='ready'", params![account,id])?;
        Ok(())
    }

    pub(super) fn change_local_tasks(&mut self, p: &V) -> Result<V> {
        valid(valid_local_task_change(p), "请核对待办内容和处理方式。")?;
        let account = self.local_owner()?;
        if p["action"] == "undo" {
            self.undo_local_change(&account, &p["changeId"])?;
            self.agent.local_change = None;
            return Ok(V::Null);
        }
        let mut rows = Vec::new();
        let mut focus = V::Null;
        self.agent_tx(|| {
            let entries = if p["action"] == "review" { items(&p["entries"]) } else { std::slice::from_ref(p) };
            for e in entries {
                let (before, t) = if p["action"] == "create" {
                    // The intermediate queued row is never visible outside the savepoint.
                    let t = self.new_task(&json!({
                        "chatId":"","businessKey":format!("personal:{}",self.id()),"title":p["title"],
                        "instruction":"","completionCriteria":"本人确认完成","source":{"type":"owner_gui","messageIds":[]}
                    }))?;
                    let mut t = merged(t, &json!({"localOnly":true,"owner":"我","status":"waiting_information","reason":"待跟进"}));
                    extend(&mut t, selected(p, &["note","dueAtMs","dueDay"]));
                    (None, t)
                } else {
                    let before = self.agent_task(s(&e["taskId"]))?;
                    check(before["accountKey"] == account && is_work(&before)
                        && yes(&before["localOnly"]) && !yes(&before["bodyDeleted"])
                        && e["version"] == digest(&before)
                        && (p["action"] == "review") == legacy_candidate(&before),
                        "conflict", "这条待办已变化，请重新核对。")?;
                    let mut t = before.clone();
                    self.apply_local_change(&mut t, p, e)?;
                    // Ignoring an observation leaves the owner's undertaking
                    // untouched, including eligibility for later resolution.
                    if p["action"]!="dismissProgress" {
                        inc(&mut t, "informationVersion", 1);
                    }
                    t["updatedAtMs"] = json!(self.now());
                    (Some(before), t)
                };
                self.save_task(&t)?;
                if t["status"] == "completed" {
                    self.record_task_outcome(&t)?;
                }
                if t["status"] != "cancelled" && focus.is_null() {
                    focus = t["taskId"].clone();
                }
                rows.push(Row {
                    id: s(&t["taskId"]).to_owned(),
                    before,
                    after: digest(&t),
                    closed: final_state(&t),
                });
            }
            Ok(())
        })?;
        let id = self.id();
        let receipt = json!({"changeId":id,"taskId":focus});
        self.agent.local_change = Some(Change {
            id,
            account,
            session: self.connection["sessionId"].clone(),
            expires: self.now() + 30_000,
            rows,
        });
        Ok(receipt)
    }

    fn apply_local_change(&self, t: &mut V, p: &V, e: &V) -> Result<()> {
        let action = s(&p["action"]);
        let allowed = match action {
            "dismissProgress" => {
                t["status"] == "waiting_information"
                    && t["participation"] == "progress"
                    && one_of(&t["beforeProgress"], &["action", "waiting", "watch"])
                    && !items(&t["contextMessageIds"]).is_empty()
            }
            "accept" => {
                t["status"] == "waiting_information"
                    && one_of(&t["participation"], &["confirm", "progress"])
            }
            "reopen" => t["status"] == "completed",
            "resume" => t["status"] == "paused",
            "pause" => t["status"] == "waiting_information",
            _ => one_of(&t["status"], &["waiting_information", "paused"]),
        };
        check(allowed, "conflict", "待办状态已变化。")?;
        match action {
            "accept" => {
                // The caller increments informationVersion, so this is now an
                // owner-managed action. Preserve its date and source binding.
                set_participation(t, "action");
            }
            "dismissProgress" => {
                let kind = t["beforeProgress"].clone();
                set_participation(t, s(&kind));
                t["contextMessageIds"].as_array_mut().unwrap().pop();
                remove(t, &["lastProgress"]);
            }
            "edit" => {
                extend(t, selected(p, &["title", "note", "dueAtMs", "dueDay"]));
                mark_edited(t);
            }
            "complete" => {
                allow(t["participation"] != "confirm", "请先确认是否加入待办。")?;
                let summary = "本人已确认业务完成。";
                extend(
                    t,
                    json!({"status":"completed","reason":summary,"pauseSource":"owner",
                    "result":{"summary":summary,"evidence":{"confirmedBy":"owner_gui","confirmedAtMs":self.now()}}}),
                );
            }
            "pause" => extend(
                t,
                json!({"status":"paused","reason":"本人已暂停任务。","pauseSource":"owner"}),
            ),
            "resume" | "reopen" => {
                if action == "reopen" {
                    t["result"] = V::Null;
                    stop_participation(t);
                }
                extend(t, json!({"status":"waiting_information","reason":"待跟进"}));
                remove(t, &["pauseSource"]);
            }
            "review" if e["choice"] != "remove" => {
                t["title"] = if e["choice"] == "keep" {
                    let original = s(&t["instruction"]).trim();
                    valid(text(&json!(original), 240), "原话较长，请改为简短标题。")?;
                    json!(original)
                } else {
                    e["title"].clone()
                };
            }
            "remove" | "review" => extend(
                t,
                json!({"status":"cancelled","reason":"本人已移出待办。","pauseSource":"owner"}),
            ),
            _ => return fail("validation", "待办操作无效。"),
        }
        Ok(())
    }

    // A manual capture or a transfer may have replaced a removed task under
    // a different task ID. Its original row digest alone cannot detect this.
    fn check_restored_sources(&self, account: &str, change: &Change) -> Result<()> {
        let mut sources = HashMap::<&str, std::collections::HashSet<&str>>::new();
        for row in &change.rows {
            let Some(before) = &row.before else { continue };
            if !row.closed || final_state(before) || !chat_id(&before["chatId"]) {
                continue;
            }
            let ids = items(&before["source"]["messageIds"]);
            if !ids.is_empty() {
                sources
                    .entry(s(&before["chatId"]))
                    .or_default()
                    .extend(ids.iter().map(s));
            }
        }
        for (chat, ids) in sources {
            let replaced = self.agent_tasks(account, Some(chat))?.iter().any(|t| {
                let key = s(&t["businessKey"]);
                (key.starts_with("saved:") || key.starts_with("tracked:"))
                    && yes(&t["localOnly"])
                    && !final_state(t)
                    && !yes(&t["bodyDeleted"])
                    && !change.rows.iter().any(|row| t["taskId"] == row.id)
                    && items(&t["source"]["messageIds"])
                        .iter()
                        .any(|mid| ids.contains(s(mid)))
            });
            check(!replaced, "conflict", "待办已变化，无法撤销。")?;
        }
        Ok(())
    }

    fn undo_local_change(&self, account: &str, id: &V) -> Result<()> {
        let Some(change) = self
            .agent
            .local_change
            .as_ref()
            .filter(|c| c.account == account && c.id == *id && !c.expired(self))
        else {
            return fail("conflict", "此次撤销已失效。");
        };
        self.agent_tx(|| {
            self.check_restored_sources(account, change)?;
            for row in &change.rows {
                let current = self.agent_task(&row.id)?;
                check(current["accountKey"] == account && digest(&current) == row.after,
                    "conflict","待办已变化，无法撤销。")?;
                if let Some(before) = &row.before {
                    if current["status"] == "completed" {
                        self.clear_pending_outcome(&row.id, account)?;
                    }
                    self.save_task(before)?;
                } else {
                    // Only undo an unmodified, just-created personal row.
                    self.db.execute("DELETE FROM agent_tasks WHERE account_key=? AND task_id=? AND business_key GLOB 'personal:*'", params![account,row.id])?;
                    self.bump_work_version();
                }
            }
            Ok(())
        })
    }
}
