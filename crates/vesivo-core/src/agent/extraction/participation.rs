//! A peer may update one item established by the owner's own speech. It
//! cannot introduce a new obligation, choose a deadline or close a task.
use super::*;

fn tracking(t: &V, generation: &V) -> bool {
    one_of(
        &t["participation"],
        &["action", "waiting", "watch", "progress"],
    ) && t["status"] == "waiting_information"
        && yes(&t["localOnly"])
        && !yes(&t["bodyDeleted"])
        && t["extractionGeneration"] == *generation
        && stable_id(generation)
        && s(&t["businessKey"]).starts_with("local:")
        && t["source"]["type"] == "owner_gui"
        && !items(&t["source"]["messageIds"]).is_empty()
}

// A later batch must still be able to supersede unread progress. Owner
// actions increment informationVersion, new statements change source.
// The full task, including prior progress, is checked again after inference.
pub(super) fn owner_version(t: &V) -> String {
    digest(&selected(
        t,
        &[
            "taskId",
            "source",
            "extractionGeneration",
            "informationVersion",
            "title",
            "status",
        ],
    ))
}

fn peer(m: &V) -> bool {
    m["source"] == "peer"
        && m["sender"]["type"] == "user"
        && stable_id(&m["sender"]["id"])
        && m["msgType"] == "text"
        && text(&m["text"], 4000)
        && stable_id(&m["messageId"])
        && !yes(&m["deleted"])
        && !yes(&m["bodyDeleted"])
        && !yes(&m["baseline"])
}

// Explicit replies take precedence. Two ordinary messages with no thread
// identifier do not establish a link just by belonging to the same group.
fn relevant(t: &V, m: &V, history: &[&V]) -> bool {
    let ids = &t["source"]["messageIds"];
    let context = &t["contextMessageIds"];
    let at = n(&m["createTimeMs"]);
    if !peer(m)
        || m["chatId"] != t["chatId"]
        || !topic::same(t, m)
        || has(context, &m["messageId"])
        || has(ids, &m["messageId"])
    {
        return false;
    }
    if stable_id(&m["parentId"]) {
        return resolution::linked(t, m) || topic::id(t).is_some();
    }
    if topic::id(t).is_some() {
        return true;
    }
    if stable_id(&m["rootId"]) {
        return has(ids, &m["rootId"]) || has(context, &m["rootId"]);
    }
    // An exact subject was extracted by the model from the owner's evidence.
    // No dictionary of phrases decides whether a statement is a commitment.
    if resolution::names_object(t, m) {
        return true;
    }
    // Only speakers in the original exchange qualify on identity alone.
    // A later update by someone else must not subscribe us to all their chat.
    let Some(origin) = history.iter().find(|row| row["messageId"] == ids[0]) else {
        return false;
    };
    let start = n(&origin["createTimeMs"]);
    at > start
        && history.iter().any(|prior| {
            n(&prior["createTimeMs"]) < start
                && prior["sender"]["id"] == m["sender"]["id"]
                && has(context, &prior["messageId"])
                && (peer(prior) || prior["source"] == "peer" && group_post(prior).is_some())
                && topic::same(prior, t)
        })
}

impl Service {
    pub(in crate::agent) fn participation_tasks(&self, p: &V) -> Result<Vec<V>> {
        let account = s(&p["accountKey"]);
        let mut tasks = self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=? AND chat_id=?
                AND status='waiting_information' AND business_key GLOB 'local:*'
                AND json_extract(task_json,'$.participation') IN ('action','waiting','watch','progress')",
            params![account, s(&p["chatId"])],
        )?;
        if tasks.is_empty() {
            return Ok(tasks);
        }
        let cfg = self.task_extraction(account)?;
        if !matches_policy(&cfg, p) {
            return Ok(Vec::new());
        }
        tasks.retain(|t| tracking(t, &cfg["generation"]));
        Ok(tasks)
    }

    pub(in crate::agent) fn queue_participation_progress(
        &self,
        p: &V,
        t: &V,
        m: &V,
        history: &[&V],
    ) -> Result<bool> {
        if !relevant(t, m, history) {
            return Ok(false);
        }
        self.queue_extraction_source(p, &t["extractionGeneration"], m, None, Some(t))
    }

    // In catch-up reads the source and a later answer may arrive together.
    // Their inbox events have already been consumed by the time the model
    // first creates this item, so start with the later part of that same read.
    pub(super) fn catch_up_participation(&self, batch: &V, t: &V, origin: &V) -> Result<()> {
        if !tracking(t, &batch["generation"]) {
            return Ok(());
        }
        let mut messages = self.list_messages(s(&t["chatId"]), None)?;
        project_group_posts(&mut messages);
        let rows: Vec<_> = messages.iter().filter(|m| topic::same(t, m)).collect();
        for m in &rows {
            if n(&m["createTimeMs"]) > n(&origin["createTimeMs"])
                && n(&m["createTimeMs"]) <= self.now()
            {
                self.queue_participation_progress(&batch["policy"], t, m, &rows)?;
            }
        }
        Ok(())
    }

    pub(super) fn progress_input(
        &self,
        batch: &V,
        local: Vec<V>,
        mut history: Vec<V>,
        since: i64,
        owner: &V,
        echoes: &HashSet<String>,
    ) -> Result<Option<Input>> {
        let Some(task) = local.into_iter().find(|t| {
            t["taskId"] == batch["progressTask"]
                && tracking(t, &batch["generation"])
                && owner_version(t) == batch["version"]
                && t["accountKey"] == batch["policy"]["accountKey"]
                && t["chatId"] == batch["policy"]["chatId"]
        }) else {
            return Ok(None);
        };
        let now = self.now();
        let receipts =
            self.prior_statements(batch, std::slice::from_ref(&task), &[], &history, since)?;
        history.retain(|m| {
            let at = n(&m["createTimeMs"]);
            at > since
                && at <= now
                && m["chatId"] == task["chatId"]
                && topic::same(&task, m)
                && !echoes.contains(s(&m["messageId"]))
                && !yes(&m["baseline"])
                && !yes(&m["deleted"])
                && !yes(&m["bodyDeleted"])
                && m["msgType"] == "text"
                && text(&m["text"], 4000)
                && m["sender"]["type"] == "user"
                && (m["source"] == "peer" && m["sender"]["id"] != *owner
                    || m["source"] == "self_unattributed" && m["sender"]["id"] == *owner)
        });
        history.extend(receipts.into_iter().filter(|m| topic::same(&task, m)));
        let origins = items(&task["source"]["messageIds"]);
        let find = |id: &V| history.iter().find(|m| m["messageId"] == *id);
        let Some(statements) = origins
            .iter()
            .map(|id| {
                find(id).filter(|m| one_of(&m["source"], &["owner_approved", "self_unattributed"]))
            })
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let original = statements[0];
        let last = statements.last().unwrap();
        if original["text"] != task["instruction"] {
            return Ok(None);
        }
        let Some(context) = items(&task["contextMessageIds"])
            .iter()
            .map(find)
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let rows: Vec<_> = history.iter().collect();
        let latest = context
            .iter()
            .chain(statements.iter())
            .map(|m| n(&m["createTimeMs"]))
            .max()
            .unwrap();
        let mut messages = Vec::new();
        for source in items(&batch["sources"]) {
            let Some(m) = find(&source["id"]) else {
                return Ok(None);
            };
            if m["createTimeMs"] != source["at"]
                || source["hash"] != text_hash(&m["text"])
                || !relevant(&task, m, &rows)
            {
                return Ok(None);
            }
            if n(&m["createTimeMs"]) > latest {
                messages.push(m.clone());
            }
        }
        if messages.is_empty() || messages.len() > MAX_BURST {
            return Ok(None);
        }
        messages.sort_by_key(|m| n(&m["createTimeMs"]));
        let mut peers = HashMap::new();
        let mut project = |m: &V| {
            let speaker = if m["source"] == "peer" {
                let next = peers.len() + 1;
                format!(
                    "peer{}",
                    peers
                        .entry(s(&m["sender"]["id"]).to_owned())
                        .or_insert(next)
                )
            } else {
                "me".to_owned()
            };
            let day = DateTime::from_timestamp_millis(n(&m["createTimeMs"]))
                .map(|d| d.with_timezone(&Local).date_naive().to_string());
            json!({"speaker":speaker,"text":excerpt(s(&m["text"]),360),"day":day})
        };
        let mut background: Vec<_> = context.iter().rev().take(4).copied().collect();
        background.push(original);
        if original != *last {
            background.push(*last);
        }
        background.sort_by_key(|m| n(&m["createTimeMs"]));
        let context: Vec<_> = background.into_iter().map(&mut project).collect();
        let updates: Vec<_> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut row = project(m);
                row["id"] = json!(i + 1);
                row
            })
            .collect();
        let kind = task.get("beforeProgress").unwrap_or(&task["participation"]);
        let body = json!({"progressOnly":true,"title":task["title"],"kind":kind,
            "context":context,"updates":updates});
        Ok(Some(Input {
            messages,
            open: vec![task],
            body,
        }))
    }

    pub(super) fn save_participation_progress(
        &self,
        input: &Input,
        index: Option<usize>,
    ) -> Result<bool> {
        let Some(i) = index else { return Ok(false) };
        let m = &input.messages[i];
        let mut task = input.open[0].clone();
        check(
            self.agent_task(s(&task["taskId"]))? == task,
            "conflict",
            "群聊事项已变化。",
        )?;
        let id = &m["messageId"];
        if has(&task["contextMessageIds"], id) {
            return Ok(false);
        }
        push(&mut task["contextMessageIds"], id.clone())?;
        if let Some(ids) = task["contextMessageIds"].as_array_mut()
            && ids.len() > 24
        {
            ids.remove(1);
        }
        if task["participation"] != "progress" {
            task["beforeProgress"] = task["participation"].clone();
        }
        extend(
            &mut task,
            json!({"participation":"progress","updatedAtMs":self.now(),
            "reason":"群聊有新进展，请核对下一步","lastProgress":head(s(&m["text"]),320)}),
        );
        self.save_task(&task)?;
        Ok(true)
    }
}

impl Input {
    pub(super) fn progress(&self, answer: &V) -> Result<Option<usize>> {
        let reply = Self::response(answer)?;
        fields(&reply, &["progress"], &[])?;
        if reply["progress"].is_null() {
            return Ok(None);
        }
        Ok(Some(index(&reply["progress"], self.messages.len())?))
    }
}
