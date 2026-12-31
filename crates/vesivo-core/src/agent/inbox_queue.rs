use super::*;
use crate::topic;
use std::collections::HashSet;

// A draft can become unsafe to send without the underlying question being
// answered. Only an explicit owner action can start this turn again.
pub(super) fn hold_for_owner(t: &mut V, kind: &str, reason: &str, at: i64) {
    remove(
        t,
        &[
            "question",
            "questionKind",
            "openQuestion",
            "decisionAnswerVersion",
            "factAnswerVersion",
            "suggestions",
            "autoRuleId",
            "ownerNote",
            "ownerQuestion",
            "priorOwnerAnswers",
            "rewrite",
            "pauseSource",
            "renewedAtMs",
            "reviewFollowUp",
        ],
    );
    extend(
        t,
        json!({"status":"waiting_owner","ownerReview":kind,"reason":reason,
        "pendingCalls":[],"documentEvidence":{},"updatedAtMs":at}),
    );
    inc(t, "informationVersion", 1);
}

// A new message may finish the thought that prompted a model question.
// Preserve owner instructions, explicit decisions and independent tool work.
pub(super) fn reply_only(t: &V) -> bool {
    is_inbox(t)
        && !human_handling::active(t)
        && t["ownerNote"].is_null()
        && t["pauseSource"].is_null()
        && !yes(&t["bodyDeleted"])
        && items(&t["pendingCalls"])
            .iter()
            .all(|c| reply_action(s(&c["name"])))
        && items(&t["steps"])
            .iter()
            .all(|step| step["name"] == "model")
        && n(&t["usage"]["writes"]) == 0
}

fn same_turn(t: &V, m: &V, previous: &V, group: bool) -> bool {
    if previous.is_null()
        || previous["chatId"] != m["chatId"]
        || !topic::same(previous, m)
        || s(&m["sender"]["id"]).is_empty()
        || previous["sender"]["id"] != m["sender"]["id"]
        || previous["sender"]["type"] != m["sender"]["type"]
        || group
            && (yes(&previous["mentionsAll"]) != yes(&m["mentionsAll"])
                || yes(&previous["unverifiedAll"]) != yes(&m["unverifiedAll"]))
        || yes(&previous["bodyDeleted"])
        || yes(&previous["deleted"])
    {
        return false;
    }
    let elapsed = n(&m["createTimeMs"]) - n(&previous["createTimeMs"]);
    let keys = ["threadId", "rootId", "parentId"];
    if keys[..2]
        .iter()
        .any(|&k| stable_id(&m[k]) && stable_id(&previous[k]) && m[k] != previous[k])
    {
        return false;
    }
    let linked = ["parentId", "rootId"].iter().any(|&k| {
        stable_id(&m[k])
            && (has(&t["source"]["messageIds"], &m[k]) || has(&t["humanFollowUps"], &m[k]))
    }) || keys
        .iter()
        .any(|&k| stable_id(&m[k]) && m[k] == previous[k]);
    if linked {
        return (0..=6 * HOUR).contains(&elapsed);
    }
    // A lone new image has no indication that it belongs to the earlier
    // upload. Keep the shorter attachment window and its own size budget.
    if vision::visual(m) && vision::visual(previous) && elapsed > 120_000 {
        return false;
    }
    let plain = keys
        .iter()
        .all(|&k| s(&m[k]).is_empty() && s(&previous[k]).is_empty());
    // Plain messages share the same quiet interval as a live conversation.
    plain && (0..30 * 60_000).contains(&elapsed) && !starts_new_topic(m)
}

// A reminder about a held request must not start a second independent draft.
// Use the existing sender, mention, topic, quote and time boundaries. A pending
// write with no receipt must keep its exact original sources for readback.
fn human_follow_up(t: &V) -> bool {
    is_inbox(t)
        && human_handling::active(t)
        && one_of(
            &t["status"],
            &["waiting_owner", "queued", "running", "unknown"],
        )
        && t["pauseSource"].is_null()
        && !yes(&t["bodyDeleted"])
}

fn continues_turn(t: &V, m: &V, history: &[&V], group: bool) -> bool {
    let last = items(&t["humanFollowUps"])
        .last()
        .unwrap_or_else(|| latest(t));
    let Some(index) = history.iter().rposition(|row| row["messageId"] == *last) else {
        return false;
    };
    let previous = history[index];
    if !same_turn(t, m, previous, group) {
        return false;
    }
    if !human_handling::active(t) {
        return true;
    }
    // A held request can outlive a newer, already answered conversation.
    // Only an explicit link can bring a follow-up back across that boundary.
    if starts_new_topic(m) {
        return false;
    }
    if stable_id(&m["parentId"]) {
        return m["parentId"] == previous["parentId"]
            || has(&t["source"]["messageIds"], &m["parentId"])
            || has(&t["humanFollowUps"], &m["parentId"]);
    }
    !history[index + 1..].iter().any(|row| {
        row["sender"]["id"] == m["sender"]["id"]
            && row["sender"]["type"] == m["sender"]["type"]
            && !yes(&row["deleted"])
            && !yes(&row["bodyDeleted"])
            && starts_new_topic(row)
    })
}

pub(super) fn starts_new_topic(m: &V) -> bool {
    static NEW_TOPIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^(?:@\S+\s+)*(?:换个话题|另(?:外一|一)(?:件事|个(?:项目|问题|话题|需求|事情))|单独(?:问|说|处理))"
    ).expect("constant pattern")
    });
    NEW_TOPIC.is_match(s(&m["text"]).trim_start())
}

// Only a still-pending explicit mention can receive unaddressed captions.
// The image can come before the mention, in the post itself or after it.
fn mentioned_picture_turn<'a>(
    messages: &'a [&'a V],
    owner: &V,
    documents: bool,
) -> Option<&'a [&'a V]> {
    let index = messages.len().checked_sub(1)?;
    let prior = vision::preceding_turn(messages, index);
    if !mentioned(prior.first()?, owner) {
        return None;
    }
    let start = index - prior.len();
    let turn = &messages[start..=index];
    let illustrated = turn
        .iter()
        .any(|m| vision::visual(m) || documents && crate::cloud::attached(m))
        || vision::preceding_turn(messages, start).iter().any(|m| {
            (vision::visual(m) || documents && crate::cloud::attached(m)) && !inbox::has_mention(m)
        });
    illustrated.then_some(turn)
}

// A timed handoff is tied to where the owner spoke. Keep the existing
// conversation-wide deadline for unthreaded traffic only.
fn quiet(p: &V, m: &V) -> bool {
    match topic::id(m) {
        Some(id) => n(&p["topicQuietUntil"][id]) > n(&m["createTimeMs"]),
        None => !p["autoUntil"].is_null(),
    }
}

impl Service {
    // Explicit replies to an already tracked message remain progress. A
    // shared word in an unrelated comment is never evidence of progress.
    fn record_linked_progress(&self, p: &V, m: &V, history: &[&V]) -> Result<bool> {
        if !stable_id(&m["parentId"]) || !text(&m["text"], 4000) {
            return Ok(false);
        }
        if !history.iter().any(|row| row["messageId"] == m["parentId"]) {
            return Ok(false);
        }
        let all = self.agent_tasks(s(&p["accountKey"]), Some(s(&p["chatId"])))?;
        let mut matching = all.into_iter().filter(|t| {
            yes(&t["localOnly"])
                && t.get("participation").is_none()
                && !yes(&t["participationStopped"])
                && !yes(&t["bodyDeleted"])
                && !final_state(t)
                && has(&t["source"]["messageIds"], &m["parentId"])
        });
        let Some(mut task) = matching.next() else {
            return Ok(false);
        };
        if matching.next().is_some() || has(&task["source"]["messageIds"], &m["messageId"]) {
            return Ok(false);
        }
        let ids = task["source"]["messageIds"]
            .as_array_mut()
            .ok_or_else(|| safe_error("storage"))?;
        ids.push(m["messageId"].clone());
        if ids.len() > 50 {
            ids.remove(1);
        }
        extend(
            &mut task,
            json!({"lastProgress":head(s(&m["text"]),320),"updatedAtMs":self.now()}),
        );
        self.save_task(&task)?;
        Ok(true)
    }
    pub(super) fn save_commitment(&self, t: &V, custom: &str, transfer: bool) -> Result<()> {
        let account = self.agent_owner()?;
        let chat = s(&t["chatId"]);
        self.agent_chat(chat)?;
        let ids = items(&t["source"]["messageIds"]);
        // Reuse an open local task even if the owner added the message first.
        // An archived capture must not consume a new request to follow up.
        let key = if transfer {
            format!("tracked:{}", s(&t["taskId"]))
        } else {
            format!("saved:{}", s(ids.last().unwrap_or(&t["taskId"])))
        };
        let jobs = self.agent_tasks(&account, Some(chat))?;
        let same_source = |job: &V| {
            yes(&job["localOnly"])
                && (job["businessKey"] == key
                    || items(&job["source"]["messageIds"])
                        .iter()
                        .any(|mid| ids.contains(mid)))
        };
        if jobs.iter().any(|job| {
            same_source(job)
                && !final_state(job)
                && !yes(&job["bodyDeleted"])
                && !legacy_candidate(job)
        }) {
            return Ok(());
        }
        if jobs
            .iter()
            .any(|job| same_source(job) && legacy_candidate(job))
        {
            return fail(
                "conflict",
                "这条消息在旧任务中，请到任务页点「核对旧任务」。",
            );
        }
        if !transfer
            && jobs.iter().any(|job| {
                same_source(job) && job["status"] == "completed" && !yes(&job["bodyDeleted"])
            })
        {
            return fail(
                "conflict",
                "这条消息对应的待办已完成，可在「已完成」中重新打开。",
            );
        }
        let incoming = t["incoming"].as_str().filter(|x| !x.is_empty());
        let title = if custom.is_empty() {
            incoming
                .unwrap_or_else(|| s(&t["title"]))
                .chars()
                .take(56)
                .collect::<String>()
        } else {
            custom.to_owned()
        };
        // Only a fresh owner action can restore a removed manual capture.
        // Keep the row identity for deduplication, and change its version so
        // an outstanding undo can no longer overwrite the new decision.
        if let Some(mut job) = jobs.into_iter().find(|job| job["businessKey"] == key) {
            check(
                !transfer
                    && yes(&job["localOnly"])
                    && is_work(&job)
                    && job["status"] == "cancelled"
                    && !yes(&job["bodyDeleted"]),
                "conflict",
                "这条消息对应的待办已变化，请到任务页核对。",
            )?;
            extend(
                &mut job,
                json!({"title":title,"status":"waiting_information","reason":"待跟进","updatedAtMs":self.now()}),
            );
            remove(&mut job, &["pauseSource"]);
            inc(&mut job, "informationVersion", 1);
            return self.save_task(&job);
        }
        let mut job=self.new_task(&json!({"chatId":chat,"businessKey":key,"title":title,"instruction":incoming.unwrap_or(&title),"completionCriteria":"本人确认完成","source":{"type":"owner_gui","messageIds":&ids[ids.len().saturating_sub(8)..]}}))?;
        // A manual capture may carry only IDs. Resolve the thread locally
        // before exposing this work to the related-task lookup.
        let originals = self.list_messages(chat, Some(&job["source"]["messageIds"]))?;
        if let Some(last) = originals.iter().find(|m| m["messageId"] == *latest(&job)) {
            allow(
                originals.iter().all(|m| topic::same(m, last)),
                "请从同一话题中选择待办来源。",
            )?;
            if let Some(id) = topic::id(last) {
                job["threadId"] = json!(id);
            }
        }
        extend(
            &mut job,
            json!({"localOnly":true,"owner":"我","status":"waiting_information","reason":"待跟进"}),
        );
        self.save_task(&job)
    }

    // Commit the event and every task transition together. The unique key is
    // retained after deleting messages, so a rescan cannot resurrect a turn.
    pub(crate) fn agent_ingest(&self, chat: &str) -> Result<bool> {
        if self.verified_connection()
            && !self.active_key()?.is_empty()
            && !yes(&self.aget("enabled", json!(false))?)
        {
            // Local retirement still applies when polling runs with drafting
            // disabled. Do not consume events or schedule model work here.
            self.reconcile_owner_replies(Some(chat))?;
            return Ok(false);
        }
        self.ingest(Some(chat))
    }
    pub(super) fn ingest(&self, only: Option<&str>) -> Result<bool> {
        let account = self.active_key()?;
        if account.is_empty()
            || !self.verified_connection()
            || self.paused
            || self.sleeping
            || self.stopping
            || self.maintenance
            || !yes(&self.aget("enabled", json!(false))?)
        {
            return Ok(false);
        }
        let chats = self.chats()?;
        let chats: HashMap<_, _> = chats.iter().map(|c| (s(&c["chatId"]), c)).collect();
        let grants = self.grants()?;
        let grants: HashMap<_, _> = grants.iter().map(|g| (s(&g["grantId"]), g)).collect();
        let owner = self.binding()?["userOpenId"].clone();
        let rule = self.reply_settings(&account)?;
        let documents = self.cloud_reading(&account)?;
        let policies = if let Some(chat) = only {
            vec![self.policy(&account, chat)?]
        } else {
            self.policies(&account)?
        };
        let mut queued = false;
        let mut focused = false;
        let mut owner_activity = false;
        let delegated=self.db.exists("SELECT 1 FROM agent_tasks WHERE account_key=? AND business_key GLOB 'delegate:*' AND status NOT IN ('completed','cancelled')", [&account])?;
        for mut p in policies {
            if !yes(&p["enabled"])
                || yes(&p["revoked"])
                || yes(&p["readBlocked"])
                || policy_deadline(&p) <= self.now()
            {
                continue;
            }
            let id = s(&p["chatId"]).to_owned();
            let Some(&chat) = chats.get(id.as_str()) else {
                continue;
            };
            let Some(&g) = grants.get(s(&p["readGrantId"])) else {
                continue;
            };
            if p["chatRevision"] != n(&chat["permissionRevision"])
                || g["decision"] != "allowed"
                || read_deadline(g) <= self.now()
                || !contains(&g["chatIds"], &id)
                || !self.chat_allowed(chat)
            {
                continue;
            }
            let mut messages = self.list_messages(&id, None)?;
            messages.sort_by_key(|m| n(&m["createTimeMs"]));
            let echoes = self.possible_reply_echoes(&account, &id, messages.iter())?;
            let now = self.now();
            let mut last_spoken = HashMap::new();
            for m in messages
                .iter()
                .filter(|m| owner_spoke(m, &owner, &echoes, now))
            {
                last_spoken.insert(topic::id(m), n(&m["createTimeMs"]));
            }
            let group = chat["chatType"] == "group";
            if group && messages.iter().any(|m| topic::valid(&m["threadId"])) {
                let mut legacy = self.a_rows(
                    "SELECT task_json FROM agent_tasks WHERE account_key=? AND chat_id=?
                     AND status NOT IN ('completed','cancelled','unknown')
                     AND json_extract(task_json,'$.threadId') IS NULL",
                    params![account, id],
                )?;
                owner_activity |= self.restore_reply_topics(&mut legacy, &messages)?;
            }
            let watch = group && !self.focus_rule(&account, &id)?.is_null();
            let mut checked_drafts = HashSet::new();
            let mut completed = None;
            let mut participating = None;
            // Preserve event order, but let a caption extend only the previous
            // turn within its own thread, even if other topics interleaved.
            let mut timelines: HashMap<_, Vec<&V>> = HashMap::new();
            for m in &messages {
                if !stable_id(&m["messageId"]) || m["chatId"] != id {
                    continue;
                }
                let topic_id = topic::id(m);
                let history = timelines.entry(topic_id).or_default();
                history.push(m);
                let spoken = last_spoken.get(&topic_id).copied().unwrap_or_default();
                let event =
                    digest(&json!({"accountKey":account,"chatId":id,"messageId":m["messageId"]}));
                if self.db.exists("SELECT 1 FROM agent_events WHERE event_id=? OR (account_key=? AND message_id=?)",params![event,account,s(&m["messageId"])])?{continue}
                // Search returns only mentions. Wait for the ordinary group
                // or thread history before consuming a potential auto-reply.
                if yes(&m["mentionAwaitingHistory"])
                    && rule["delivery"] == "auto"
                    && includes_chat(s(&rule["scope"]), chat)
                    && n(&m["createTimeMs"]) > n(&rule["afterMs"])
                {
                    continue;
                }
                self.agent_tx(|| {
                    let mut disposition = "ignored";
                    let mut task_id = None;
                    let at = n(&m["createTimeMs"]);
                    let fresh = (!yes(&g["automatic"]) || at > n(&g["approvedAtMs"]))
                        && m["firstSeenMs"].as_i64().unwrap_or(at) >= n(&p["activatedAtMs"])
                        && g["earliestReadSec"]
                            .as_i64()
                            .is_some_and(|sec| at >= sec.saturating_mul(1000))
                        && at <= self.now()
                        && !yes(&m["baseline"])
                        && !yes(&m["bodyDeleted"])
                        && !yes(&m["deleted"]);
                    let routable = if topic_id.is_some() {
                        topic::valid(&m["threadId"])
                    } else {
                        !topic::required(chat)
                    };
                    let addressed = routable
                        && includes_chat(s(&rule["scope"]), chat)
                        && (!group || mentioned(m, &owner));
                    let mut clue = false;
                    if fresh
                        && routable
                        && m["source"] == "peer"
                        && m["sender"]["type"] == "user"
                        && m["msgType"] == "text"
                        && !s(&m["text"]).trim().is_empty()
                        && !yes(&g["collectionPaused"])
                        && m["sender"]["id"] != owner
                    {
                        // Observations are non-exclusive and never own the inbox event.
                        // An urgent question may also update several prior delegations.
                        if yes(&p["modelConsent"])
                            && p["modelFingerprint"] == self.model["fingerprint"]
                        {
                            if completed.is_none() {
                                completed = Some(self.feedback_candidates(&p)?);
                            }
                            if let Some(candidates) = &mut completed {
                                queued |= self.queue_feedback(candidates, m, history, group)?;
                            }
                        }
                        if delegated {
                            (task_id, clue) = self.route_delegation(&p, m, group)?;
                        }
                        if task_id.is_some() {
                            queued = true;
                            disposition = "delegation";
                        } else if addressed && !clue && at > spoken {
                            queued |= self.delegation_signal(&p, m)?;
                        }
                    }
                    let peer = fresh
                        && task_id.is_none()
                        && addressed
                        && (at > spoken || !yes(&p["draftOnly"]))
                        && (!yes(&p["draftOnly"]) || m["sender"]["type"] == "user")
                        && m["source"] == "peer"
                        && yes(&m["eligibleForReply"])
                        && (vision::ordinary_input(m)
                            || !documents.is_null()
                                && at > n(&documents["afterMs"])
                                && crate::cloud::attached(m));
                    if fresh
                        && at > spoken
                        && group
                        && task_id.is_none()
                        && routable
                        && !addressed
                        && !topic::taken_over(&p, m)
                        && includes_chat(s(&rule["scope"]), chat)
                        && !inbox::has_mention(m)
                        && yes(&m["eligibleForReply"])
                        && vision::reply_input(m)
                        && let Some(turn) =
                            mentioned_picture_turn(history, &owner, !documents.is_null())
                        && n(&turn[0]["createTimeMs"]) > spoken
                    {
                        task_id = self.extend_mentioned_turn(&p, turn)?;
                        if task_id.is_some() {
                            queued = true;
                            disposition = "queued";
                        }
                    }
                    if fresh && watch && m["source"] == "peer" {
                        // With an explicit handoff, mentions have no inbox
                        // turn. Keep them visible to the existing group watch.
                        let owner_replies = yes(&p["takenOver"]) && p["autoUntil"].is_null();
                        if task_id.is_none()
                            && (owner_replies || !mentioned(m, &owner))
                            && self.focus_enqueue(chat, &p, m, g)?
                        {
                            focused = true;
                        }
                        if vision::reply_input(m)
                            && m["sender"]["type"] == "user"
                            && checked_drafts.insert(topic_id)
                        {
                            self.review_focus_for_message(&account, &id, m)?;
                        }
                    }
                    if fresh && yes(&p["draftOnly"]) && m["sender"]["type"] == "user" {
                        let post = if group {
                            extraction::group_post(m)
                        } else {
                            None
                        };
                        let speech = post.as_ref().unwrap_or(m);
                        if speech["msgType"] == "text" && owner_spoke(m, &owner, &echoes, now) {
                            queued |= self.queue_extraction(&p, speech, None)?;
                        } else if speech["msgType"] == "text" && m["source"] == "peer" {
                            if group
                                && routable
                                && yes(&p["inherited"])
                                && yes(&p["modelConsent"])
                                && p["modelFingerprint"] == self.model["fingerprint"]
                                && !yes(&g["collectionPaused"])
                                && m["sender"]["id"] != owner
                            {
                                if participating.is_none() {
                                    participating = Some(self.participation_tasks(&p)?);
                                }
                                for t in participating.iter().flatten() {
                                    queued |=
                                        self.queue_participation_progress(&p, t, speech, history)?;
                                }
                            }
                            if post.is_none() {
                                owner_activity |= self.record_linked_progress(&p, m, history)?;
                            }
                        }
                    }
                    if fresh && m["source"] == "self_unattributed" {
                        owner_activity = true;
                        disposition = "self_unattributed";
                        self.learning_manual(&p, m, &messages, s(&owner))?;
                        if owner_spoke(m, &owner, &echoes, now) {
                            self.takeover(&mut p, true, Some(m))?;
                        }
                    } else if peer || task_id.is_some() && disposition == "delegation" {
                        if let Some(id) = topic_id {
                            if at > spoken
                                && quiet(&p, m)
                                && at + 30 * 60_000 > n(&p["topicQuietUntil"][id])
                            {
                                p["topicQuietUntil"][id] = json!(at + 30 * 60_000);
                                self.save_policy(&p)?;
                            }
                        } else if at > spoken
                            && let Some(until) = p["autoUntil"].as_i64()
                        {
                            // A real follow-up can be drafted immediately. Only
                            // automatic sending waits for a quiet interval.
                            // Explicit handoff has no deadline and stays put.
                            p["takenOver"] = json!(false);
                            p["autoUntil"] = if at < until {
                                json!(until.max(at + 30 * 60_000))
                            } else {
                                V::Null
                            };
                            self.save_policy(&p)?;
                        }
                    }
                    if peer {
                        // A delayed message predating owner speech can still
                        // answer a delegated task. It cannot start a reply.
                        let held;
                        let effective = if at <= spoken {
                            held = merged(p.clone(), &json!({"takenOver":true,"autoUntil":null}));
                            &held
                        } else {
                            &p
                        };
                        let review;
                        let delivery = if clue {
                            review = merged(rule.clone(), &json!({"delivery":"review"}));
                            &review
                        } else {
                            &rule
                        };
                        task_id = self.queue_incoming(
                            effective,
                            m,
                            &event,
                            delivery,
                            group.then_some(&owner),
                            history,
                        )?;
                        if task_id.is_some() {
                            queued = true;
                            disposition = "queued";
                        } else {
                            disposition = "handled";
                        }
                    }
                    self.db.execute(
                        "INSERT INTO agent_events VALUES (?,?,?,?,?,?,?)",
                        params![
                            event,
                            account,
                            id,
                            s(&m["messageId"]),
                            task_id,
                            disposition,
                            self.now()
                        ],
                    )?;
                    Ok(())
                })?;
            }
        }
        if queued || focused || owner_activity {
            self.changed()?
        }
        Ok(queued)
    }
    // A caption or screenshot can complete a pending @mention. Keep the
    // addressed message as the sole reply target. Never start a new group
    // reply here, or reopen a closed, declined or owner-edited draft.
    fn extend_mentioned_turn(&self, p: &V, turn: &[&V]) -> Result<Option<String>> {
        let account = s(&p["accountKey"]);
        let chat = s(&p["chatId"]);
        let anchor = &turn[0]["messageId"];
        let Some(mut task) = self
            .agent_tasks(account, Some(chat))?
            .into_iter()
            .rev()
            .find(|t| {
                (reply_only(t) || human_follow_up(t))
                    && topic::same(t, turn[0])
                    && (t["ownerReview"].is_null()
                        || one_of(
                            &t["ownerReview"],
                            &["skip", "broadcast", "human", "handling"],
                        ))
                    && (t["status"] == "queued" || t["status"] == "waiting_owner")
                    && latest(t) == anchor
            })
        else {
            return Ok(None);
        };
        if task["imageFollowUps"].is_null() {
            task["imageFollowUps"] = json!([]);
        }
        for m in &turn[1..] {
            if !has(&task["imageFollowUps"], &m["messageId"]) {
                owner_decision::remember_unanswered(&mut task, &m["messageId"]);
                push(&mut task["imageFollowUps"], m["messageId"].clone())?;
            }
        }
        inc(&mut task, "messageGeneration", 1);
        if human_handling::active(&task) {
            self.return_to_human(&mut task, false)?;
            return Ok(Some(s(&task["taskId"]).to_owned()));
        }
        inc(&mut task, "informationVersion", 1);
        if task["ownerReview"] == "broadcast" {
            // Keep supplementary images on the original turn without
            // opening a model request before the owner chooses to draft.
            task["updatedAtMs"] = json!(self.now());
            self.save_task(&task)?;
            return Ok(Some(s(&task["taskId"]).to_owned()));
        }
        // A supplement to an open question or review may update its draft,
        // but it cannot give the agent permission to send the reply.
        if task["status"] == "waiting_owner" || draft_for_review(&task) || quiet(p, turn[0]) {
            remove(&mut task, &["autoRuleId"]);
            task["reviewFollowUp"] = json!(true);
        }
        remove(
            &mut task,
            &[
                "ownerReactions",
                "imageSources",
                "question",
                "questionKind",
                "suggestions",
                "ownerReview",
                "rewrite",
            ],
        );
        extend(
            &mut task,
            json!({"pendingCalls":[],"documentEvidence":{},"reason":null,"status":"queued","updatedAtMs":self.now()}),
        );
        let id = s(&task["taskId"]);
        self.save_task(&task)?;
        self.save_context(id, &json!([]))?;
        self.invalidate(account, chat, Some(id))?;
        Ok(Some(id.to_owned()))
    }
    // When a tentative correlation proves unrelated, release the event once
    // to ordinary drafting. Never re-ingest it or authorize a second send.
    pub(super) fn return_to_inbox(&self, t: &V, m: &V) -> Result<()> {
        let account = s(&t["accountKey"]);
        let chat = s(&m["chatId"]);
        let row = self.agent_chat(chat)?;
        let owner = &self.binding()?["userOpenId"];
        let mut rule = self.reply_settings(account)?;
        let group = row["chatType"] == "group";
        let p = self.policy(account, chat)?;
        if !includes_chat(s(&rule["scope"]), &row)
            || group && !mentioned(m, owner)
            || !yes(&m["eligibleForReply"])
            || topic::taken_over(&p, m)
            || !contains(&p["actions"], "reply")
        {
            return Ok(());
        }
        let event = digest(&json!({"accountKey":account,"chatId":chat,"messageId":m["messageId"]}));
        let released=self.db.execute("UPDATE agent_events SET disposition='handled',task_id=NULL WHERE event_id=? AND account_key=? AND task_id=? AND disposition='delegation'",
            params![event,account,s(&t["taskId"])])?;
        if released == 0 {
            return Ok(());
        }
        let mut rows = self.list_messages(chat, None)?;
        rows.retain(|row| topic::same(row, m));
        if rows.iter().any(|row| {
            row["source"] == "self_unattributed"
                && !yes(&row["deleted"])
                && n(&row["createTimeMs"]) >= n(&m["createTimeMs"])
        }) {
            return Ok(());
        }
        rows.retain(|row| n(&row["createTimeMs"]) <= n(&m["createTimeMs"]));
        rows.sort_by_key(|row| n(&row["createTimeMs"]));
        rule["delivery"] = json!("review");
        if let Some(id) = self.queue_incoming(
            &p,
            m,
            &event,
            &rule,
            group.then_some(owner),
            &rows.iter().collect::<Vec<_>>(),
        )? {
            self.db.execute(
                "UPDATE agent_events SET disposition='queued',task_id=? WHERE event_id=?",
                params![id, event],
            )?;
        }
        Ok(())
    }
    fn queue_incoming(
        &self,
        p: &V,
        m: &V,
        event: &str,
        rule: &V,
        group_owner: Option<&V>,
        messages: &[&V],
    ) -> Result<Option<String>> {
        let group = group_owner.is_some();
        let awaiting_choice = broadcast_needs_decision(rule)
            && yes(&m["mentionsAll"])
            && group_owner.is_some_and(|owner| !has(&m["mentionOpenIds"], owner));
        let owner_replies = yes(&p["takenOver"]) && p["autoUntil"].is_null();
        if owner_replies && yes(&p["draftOnly"]) {
            return Ok(None);
        }
        let account = s(&p["accountKey"]);
        let chat = s(&p["chatId"]);
        let jobs = self
            .agent_tasks(account, Some(chat))?
            .into_iter()
            .filter(|t| !final_state(t) && !yes(&t["bodyDeleted"]) && topic::same(t, m))
            .collect::<Vec<_>>();
        let waiting = jobs
            .iter()
            .filter(|t| {
                !awaiting_choice
                    && !yes(&p["draftOnly"])
                    && is_work(t)
                    && !delegation::managed(t)
                    && !yes(&t["localOnly"])
                    && t["status"] == "waiting_information"
                    && (!group
                        || items(&t["source"]["messageIds"])
                            .iter()
                            .all(|id| messages.iter().any(|m| m["messageId"] == *id)))
            })
            .collect::<Vec<_>>();
        let current = jobs
            .iter()
            .rev()
            .find(|t| {
                !owner_replies
                    && (human_follow_up(t)
                        || reply_only(t)
                            && one_of(
                                &t["status"],
                                &["running", "queued", "waiting_information", "waiting_owner"],
                            )
                            && (t["ownerReview"].is_null()
                                || awaiting_choice && t["ownerReview"] == "broadcast"
                                || one_of(&t["ownerReview"], &["skip", "draft_failed"])))
                    && continues_turn(t, m, messages, group)
            })
            .or_else(|| {
                if waiting.len() == 1 {
                    Some(waiting[0])
                } else {
                    None
                }
            });
        // Still allow the one waiting delegated task to receive evidence.
        // Never create or reopen a reply turn during an explicit handoff.
        if owner_replies && current.is_none() {
            return Ok(None);
        }
        let mut t=match current{Some(t)=>t.clone(),None=>self.new_task(&json!({"chatId":chat,"businessKey":format!("inbox:{event}"),"title":"会话回复","instruction":"结合整轮对话判断是否需要回复，必要时请本人补充。","completionCriteria":"回复已核对、本人接管或本人确认无需处理。","source":{"type":"message","messageIds":[]}}))?};
        // Keep the dispatch sources and turn unchanged until readback. New
        // reminders must not open another reply while the first is uncertain.
        if t["status"] == "unknown" && human_handling::active(&t) {
            if t["humanFollowUps"].is_null() {
                t["humanFollowUps"] = json!([]);
            }
            push(&mut t["humanFollowUps"], m["messageId"].clone())?;
            self.save_task(&t)?;
            return Ok(Some(s(&t["taskId"]).to_owned()));
        }
        // Adding a clarification to a pending question or draft cannot
        // promote that unfinished conversation to an automatic send.
        let review = quiet(p, m)
            || draft_for_review(&t)
            || t["status"] == "waiting_owner"
            || current.is_some() && t["autoRuleId"] != rule["id"];
        if !has(&t["source"]["messageIds"], &m["messageId"]) {
            owner_decision::remember_unanswered(&mut t, &m["messageId"]);
            push(&mut t["source"]["messageIds"], m["messageId"].clone())?
        }
        if let Some(id) = topic::id(m) {
            t["threadId"] = json!(id);
        }
        inc(&mut t, "messageGeneration", 1);
        if human_handling::active(&t) {
            t["incoming"] = json!(head(vision::content(m), 600));
            t["lastMessageMs"] = m["createTimeMs"].clone();
            self.return_to_human(&mut t, false)?;
            return Ok(Some(s(&t["taskId"]).to_owned()));
        }
        inc(&mut t, "informationVersion", 1);
        if is_inbox(&t) {
            t["dueAtMs"] = V::Null
        }
        remove(
            &mut t,
            &[
                "ownerNote",
                "ownerQuestion",
                "priorOwnerAnswers",
                "ownerReactions",
                "rewrite",
                "question",
                "questionKind",
                "suggestions",
                "autoRuleId",
                "renewedAtMs",
                "reviewFollowUp",
                "ownerReview",
                "mentionsAll",
            ],
        );
        if group && yes(&m["mentionsAll"]) {
            t["mentionsAll"] = json!(true);
        }
        if is_inbox(&t) && review {
            t["reviewFollowUp"] = json!(true);
        } else if is_inbox(&t)
            && rule["delivery"] == "auto"
            && contains(&self.connection["scopeGranted"], feishu::REACTION_READ)
            && n(&m["createTimeMs"]) > n(&rule["afterMs"])
            && group_owner.is_none_or(|owner| confirmed_mention(m, owner, rule))
        {
            t["autoRuleId"] = rule["id"].clone();
        }
        remove(&mut t, &["imageSources"]);
        extend(
            &mut t,
            json!({"trigger":"message","pendingCalls":[],"documentEvidence":{},"incoming":head(vision::content(m),600),"lastMessageMs":m["createTimeMs"],"updatedAtMs":self.now()}),
        );
        if awaiting_choice {
            hold_for_owner(
                &mut t,
                "broadcast",
                "这条群消息 @了所有人，需要回复吗？",
                self.now(),
            );
        } else if reply_draft(&t, p) && self.now() - n(&m["createTimeMs"]) > 6 * HOUR {
            hold_for_owner(
                &mut t,
                "aged",
                "这条消息已超过 6 小时，请先查看原文。",
                self.now(),
            );
        } else {
            extend(&mut t, json!({"status":"queued","reason":null}));
            remove(&mut t, &["pauseSource"]);
        }
        let id = s(&t["taskId"]);
        self.save_task(&t)?;
        self.save_context(id, &json!([]))?;
        self.invalidate(account, chat, Some(id))?;
        Ok(Some(id.to_owned()))
    }
    pub(crate) fn recheck_inbox(&self) -> Result<()> {
        if self.verified_connection() && !self.active_key()?.is_empty() {
            self.reconcile_owner_replies(None)?;
            self.retire_stale(true)?;
            self.combine_waiting_replies()?;
        }
        Ok(())
    }

    // Previous versions split follow-ups whenever the model had asked a
    // question. On reconnect, fold only adjacent unanswered messages. Keep
    // the original rows and receipts, never replay a model or a send here.
    fn combine_waiting_replies(&self) -> Result<()> {
        let account = self.active_key()?;
        let mut waiting = HashMap::<String, Vec<V>>::new();
        for task in self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=? AND status='waiting_owner' AND business_key LIKE 'inbox:%' ORDER BY rowid",
            [&account],
        )? {
            if reply_only(&task) && items(&task["pendingCalls"]).is_empty()
                && task["question"].is_null() && task["openQuestion"].is_null()
                && task["renewedAtMs"].is_null()
                && (task["ownerReview"].is_null() || one_of(&task["ownerReview"], &["owner_speaking","aged","skip"]))
                && !items(&task["source"]["messageIds"]).is_empty()
            {
                waiting.entry(s(&task["chatId"]).to_owned()).or_default().push(task);
            }
        }
        let mut changed = false;
        let rules = self.reply_settings(&account)?;
        let owner = self.binding()?["userOpenId"].clone();
        for c in self.chats()? {
            let chat = s(&c["chatId"]);
            let Some(mut turns) = waiting.remove(chat) else {
                continue;
            };
            if turns.len() < 2 || !self.chat_allowed(&c) || !includes_chat(s(&rules["scope"]), &c) {
                continue;
            }
            let group = c["chatType"] == "group";
            let mut messages = self.list_messages(chat, None)?;
            messages.sort_by_key(|m| n(&m["createTimeMs"]));
            let positions: HashMap<_, _> = messages
                .iter()
                .enumerate()
                .map(|(i, m)| (s(&m["messageId"]), i))
                .collect();
            turns.sort_by_key(|t| n(&t["lastMessageMs"]));
            let mut prior: Option<(V, usize)> = None;
            for mut next in turns {
                let ids = items(&next["source"]["messageIds"]);
                let Some(&start) = positions.get(s(&ids[0])) else {
                    prior = None;
                    continue;
                };
                let end = start + ids.len();
                if end > messages.len()
                    || !ids.iter().zip(&messages[start..end]).all(|(id, m)| {
                        *id == m["messageId"]
                            && topic::same(m, &next)
                            && yes(&m["eligibleForReply"])
                            && !yes(&m["baseline"])
                            && (!group || mentioned(m, &owner))
                    })
                    || self.uncertain(s(&next["taskId"]))?
                {
                    prior = None;
                    continue;
                }
                if let Some((mut old, previous_end)) = prior.take()
                    && previous_end == start
                    && old["ownerReview"] == next["ownerReview"]
                    && (old["ownerReview"] != "owner_speaking" || old["reason"] == next["reason"])
                    && same_turn(&old, &messages[start], &messages[start - 1], group)
                {
                    let mut combined = items(&old["source"]["messageIds"]).to_vec();
                    combined.extend_from_slice(ids);
                    next["source"]["messageIds"] = V::Array(combined);
                    inc(&mut next, "messageGeneration", 1);
                    inc(&mut next, "informationVersion", 1);
                    remove(
                        &mut next,
                        &[
                            "autoRuleId",
                            "question",
                            "questionKind",
                            "suggestions",
                            "imageSources",
                            "ownerReactions",
                        ],
                    );
                    if next["ownerReview"].is_null() {
                        next["reason"] = json!("这些来信可以一起回复。");
                    }
                    extend(
                        &mut old,
                        json!({"status":"cancelled","mergedInto":next["taskId"],"reason":"已并入同一轮来信"}),
                    );
                    inc(&mut old, "informationVersion", 1);
                    self.agent_tx(|| {
                        for t in [&old, &next] {
                            let id = s(&t["taskId"]);
                            self.invalidate(&account, chat, Some(id))?;
                            self.save_context(id, &json!([]))?;
                            self.save_task(t)?;
                        }
                        Ok(())
                    })?;
                    changed = true;
                }
                prior = Some((next, end));
            }
        }
        if changed {
            self.changed()?
        }
        Ok(())
    }
    // The platform reported an edit or recall before any write. Drop the
    // obsolete plan and show the remaining turn for a new owner decision.
    pub(super) fn hold_changed_reply(&self, t: &mut V) -> Result<()> {
        self.invalidate(s(&t["accountKey"]), s(&t["chatId"]), Some(s(&t["taskId"])))?;
        let focus = !t["focusDraft"].is_null();
        let reaction = t["pendingCalls"][0]["name"] == "messages_react";
        let reason = if reaction {
            "原消息已变化，未添加表情。请查看最新消息。"
        } else if t["cloudGeneration"].is_string() {
            "来信、云文档或访问权限已变化，未发送。请重新起草。"
        } else {
            "原来信已修改或撤回，未发送。请查看最新消息。"
        };
        hold_for_owner(t, if focus { "focus" } else { "scope" }, reason, self.now());
        remove(
            t,
            &[
                "incoming",
                "imageSources",
                "cloudGeneration",
                "cloudDocuments",
                "cloudSources",
                "draftCheck",
                "contextMessageIds",
            ],
        );
        let sources = self.list_messages(s(&t["chatId"]), Some(&approvals::reply_sources(t)))?;
        let recalled = |id: &V| {
            sources
                .iter()
                .any(|m| m["messageId"] == *id && yes(&m["deleted"]))
        };
        if let Some(ids) = t["source"]["messageIds"].as_array_mut() {
            ids.retain(|id| !recalled(id));
        }
        if let Some(ids) = t.get_mut("imageFollowUps").and_then(V::as_array_mut) {
            ids.retain(|id| !recalled(id));
        }
        if latest(t).is_null() || focus && recalled(&t["focusDraft"]["target"]) {
            let reason = if reaction {
                "原消息已撤回，未添加表情。"
            } else {
                "原来信已撤回，未发送。"
            };
            extend(t, json!({"status":"cancelled","reason":reason}));
        } else if let Some(m) = sources.iter().find(|m| {
            m["messageId"] == *latest(t)
                && yes(&m["eligibleForReply"])
                && !yes(&m["baseline"])
                && vision::reply_input(m)
        }) {
            t["incoming"] = json!(head(vision::content(m), 600));
            if focus && t["focusDraft"]["target"] == m["messageId"] {
                // Keep the watch, item, timestamp and target pinned. A new
                // draft must still satisfy every check in agent_base.
                t["focusDraft"]["body"] = json!(vision::content_hash(m));
            }
        }
        self.save_context(s(&t["taskId"]), &json!([]))?;
        self.save_task(t)
    }
    pub(super) fn retire_stale(&self, notify: bool) -> Result<()> {
        let a = self.active_key()?;
        let rule = self.reply_settings(&a)?;
        let owner = self.binding()?["userOpenId"].clone();
        let chats = self.chats()?;
        for mut t in self.agent_tasks(&a, None)? {
            if (!is_inbox(&t) && t["focusDraft"].is_null())
                || final_state(&t)
                || t["status"] == "unknown"
                || !t["ownerReview"].is_null() && t["status"] == "waiting_owner"
                || t["status"] == "paused"
                || yes(&t["bodyDeleted"])
            {
                continue;
            }
            let Some(chat) = chats
                .iter()
                .find(|c| c["chatId"] == t["chatId"] && yes(&c["selected"]))
            else {
                continue;
            };
            let out = !includes_chat(s(&rule["scope"]), chat);
            if t["status"] == "running" && !out {
                continue;
            }
            let id = s(&chat["chatId"]);
            let target = self
                .list_messages(id, Some(&json!([latest(&t)])))?
                .into_iter()
                .find(|m| m["messageId"] == *latest(&t))
                .unwrap_or_default();
            let old = !target.is_null()
                && self.now() - reply_review_start(&t, n(&target["createTimeMs"])) > 6 * HOUR
                && reply_draft(&t, &self.policy(&a, id)?);
            let focus = !t["focusDraft"].is_null();
            if focus {
                let r = self.focus_rule(&a, id)?;
                if !out
                    && r["ruleId"] == t["focusDraft"]["ruleId"]
                    && (r["until"].is_null() || n(&r["until"]) > self.now())
                    && yes(&target["eligibleForReply"])
                    && !yes(&target["deleted"])
                    && !yes(&target["bodyDeleted"])
                {
                    continue;
                }
            } else if !out && (chat["chatType"] != "group" || mentioned(&target, &owner)) {
                // The age limit stops unattended work. An unsent draft can
                // stay in review without making its expired approval usable.
                let waiting_draft = t["status"] == "waiting_owner"
                    && items(&t["pendingCalls"]).len() == 1
                    && reply_action(s(&t["pendingCalls"][0]["name"]))
                    && yes(&target["eligibleForReply"])
                    && !yes(&target["deleted"])
                    && !yes(&target["bodyDeleted"]);
                if !old || waiting_draft {
                    continue;
                }
            }
            if t.get("incoming").is_none()
                && !yes(&target["bodyDeleted"])
                && !yes(&target["deleted"])
                && target["text"].is_string()
            {
                t["incoming"] = json!(head(s(&target["text"]), 600));
            }
            if self.uncertain(s(&t["taskId"]))? {
                continue;
            }
            self.invalidate(&a, id, Some(s(&t["taskId"])))?;
            hold_for_owner(
                &mut t,
                if old && !out { "aged" } else { "scope" },
                if out {
                    "超出当前回复范围，请核对。"
                } else if focus {
                    "关注或原文已失效，请核对。"
                } else if old {
                    "这条消息已超过 6 小时，请先查看原文。"
                } else {
                    "未明确 @ 我或 @ 所有人，请核对。"
                },
                self.now(),
            );
            self.save_context(s(&t["taskId"]), &json!([]))?;
            self.save_task(&t)?;
            if notify {
                self.changed()?
            }
        }
        Ok(())
    }
}
