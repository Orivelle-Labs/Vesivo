//! The model judges meaning. Only the local, scoped transcript can bind a
//! later owner statement to a particular unedited automatic task.
use super::*;

pub(super) fn automatic(t: &V, generation: &V) -> bool {
    t["extractionGeneration"] == *generation
        && s(&t["businessKey"]).starts_with("local:")
        && yes(&t["localOnly"])
        && t["source"]["type"] == "owner_gui"
        && !items(&t["source"]["messageIds"]).is_empty()
        && t["status"] == "waiting_information"
        && t["informationVersion"] == 0
        && !yes(&t["bodyDeleted"])
        && text(&t["title"], 240)
}

// A reply can quote the request rather than our subsequent promise.
pub(super) fn linked(t: &V, m: &V) -> bool {
    topic::same(t, m)
        && (quotes(t, m)
            || stable_id(&m["parentId"]) && has(&t["contextMessageIds"], &m["parentId"]))
}

pub(super) fn names_object(t: &V, m: &V) -> bool {
    let object = s(&t["extractionObject"]);
    object
        .chars()
        .filter(|c| c.is_alphanumeric())
        .nth(1)
        .is_some()
        && s(&t["title"]).contains(object)
        && s(&m["text"]).contains(object)
        && subjects::specific(object, s(&t["title"]))
}

pub(super) fn matches_item(t: &V, m: &V) -> bool {
    if !topic::same(t, m) {
        return false;
    }
    if stable_id(&m["parentId"]) {
        linked(t, m)
    } else {
        t["extractionThread"] == topic_key(m) && names_object(t, m)
    }
}

#[derive(Default)]
pub(super) struct Links {
    pub(super) open: Vec<V>,
    required: HashSet<String>,
    target: HashMap<String, usize>,
}

impl Links {
    pub(super) fn new(batch: &V, candidates: &[V], history: &[V], local: Vec<V>) -> Self {
        let mut links = Self::default();
        let by_id: HashMap<_, _> = history.iter().map(|m| (s(&m["messageId"]), m)).collect();
        let review = yes(&batch["reviewOnly"]);
        if !review {
            for candidate in candidates {
                links.include_followups(candidate, history);
            }
        }
        let quoted = |t: &V| candidates.iter().any(|m| linked(t, m));
        let mut open = local
            .into_iter()
            .rev()
            .filter(|t| {
                automatic(t, &batch["generation"])
                    && candidates.iter().all(|m| topic::same(t, m))
                    && (quoted(t) || t["extractionThread"] == batch["thread"])
            })
            .collect::<Vec<_>>();
        open.sort_by_key(|t| {
            if quoted(t) {
                0
            } else if candidates
                .iter()
                .any(|m| !stable_id(&m["parentId"]) && names_object(t, m))
            {
                1
            } else {
                2
            }
        });
        // Resolve ambiguity before truncating the displayed list. Neither a
        // shared topic nor a task number supplied by the model is proof.
        for m in candidates {
            let parent = &m["parentId"];
            let quoted = stable_id(parent);
            if quoted && !by_id.contains_key(s(parent)) {
                continue;
            }
            let mut matches = open.iter().enumerate().filter(|(_, t)| matches_item(t, m));
            let Some((idx, t)) = matches.next() else {
                continue;
            };
            if idx >= 8 || matches.next().is_some() || t["participation"] == "confirm" {
                continue;
            }
            if review && t["taskId"] != batch["reviewTask"] {
                continue;
            }
            let sources = items(&t["source"]["messageIds"]);
            let Some(original) = by_id.get(s(&sources[0])) else {
                continue;
            };
            // Local creation time can postdate both messages. Use the
            // platform chronology, including any subsequent amendments.
            if !one_of(
                &original["source"],
                &["self_unattributed", "owner_approved"],
            ) || original["text"] != t["instruction"]
                || !sources.iter().all(|id| {
                    by_id
                        .get(s(id))
                        .is_some_and(|p| n(&p["createTimeMs"]) < n(&m["createTimeMs"]))
                })
            {
                continue;
            }
            if let Some(anchor) = by_id.get(s(parent)) {
                if n(&anchor["createTimeMs"]) >= n(&m["createTimeMs"])
                    || anchor["source"] == "peer" && !has(&t["contextMessageIds"], parent)
                {
                    continue;
                }
                links.require(anchor);
            } else if !s(&original["text"]).contains(s(&t["extractionObject"])) {
                // When the original promise says only "I'll look", include
                // the request which supplied the object as well.
                let Some(request) = items(&t["contextMessageIds"])
                    .iter()
                    .filter_map(|id| by_id.get(s(id)))
                    .find(|row| {
                        names_object(t, row) && n(&row["createTimeMs"]) < n(&m["createTimeMs"])
                    })
                else {
                    continue;
                };
                links.require(request);
            }
            links.require(original);
            if let Some(last) = by_id.get(s(latest(t))) {
                links.require(last);
            }
            links
                .target
                .insert(s(&m["messageId"]).to_owned(), if review { 0 } else { idx });
        }
        if review {
            open.retain(|t| t["taskId"] == batch["reviewTask"]);
        } else {
            open.truncate(8);
        }
        links.open = open;
        links
    }

    // A later quote can already be present during catch-up. With no
    // explicit parent, follow only the preceding peer turn, never every
    // quoted topic in the last two hours.
    fn include_followups(&mut self, c: &V, history: &[V]) {
        let request = if stable_id(&c["parentId"]) {
            history.iter().find(|m| m["messageId"] == c["parentId"])
        } else if topic_key(c).is_null() {
            history
                .iter()
                .filter(|m| m["source"] == "peer" && related(c, m))
                .max_by_key(|m| n(&m["createTimeMs"]))
        } else {
            None
        };
        for reply in history.iter().filter(|m| {
            m["source"] == "self_unattributed"
                && stable_id(&m["parentId"])
                && (1..=DAY).contains(&(n(&m["createTimeMs"]) - n(&c["createTimeMs"])))
        }) {
            if reply["parentId"] == c["messageId"] {
                self.require(reply);
            } else if let Some(parent) = request
                && parent["messageId"] == reply["parentId"]
            {
                self.require(parent);
                self.require(reply);
            }
        }
    }

    fn require(&mut self, m: &V) {
        self.required.insert(s(&m["messageId"]).to_owned());
    }
    pub(super) fn keep(&self, m: &V) -> bool {
        self.required.contains(s(&m["messageId"]))
    }
    pub(super) fn context_present(&self, rows: &[V]) -> bool {
        self.required
            .iter()
            .all(|mid| rows.iter().any(|m| m["messageId"] == *mid))
    }
    pub(super) fn can_complete(&self, m: &V) -> Option<usize> {
        self.target.get(s(&m["messageId"])).copied()
    }
}

pub(super) struct Completion {
    existing: usize,
    owner: usize,
}

pub(super) struct Changes {
    pub(super) plans: Vec<Plan>,
    pub(super) completed: Vec<Completion>,
}

impl Input {
    pub(super) fn changes(&self, plans: Vec<Plan>, rows: Option<&V>) -> Result<Changes> {
        if yes(&self.body["reviewOnly"]) && !plans.is_empty() {
            return Err(bad());
        }
        let mut completed = Vec::new();
        if let Some(value) = rows {
            let rows = value
                .as_array()
                .filter(|v| v.len() <= MAX_BURST)
                .ok_or_else(bad)?;
            let mut seen = HashSet::new();
            for row in rows {
                fields(row, &["existing", "owner"], &[])?;
                let existing = index(&row["existing"], self.open.len())?;
                let owner = index(&row["owner"], self.messages.len())?;
                let evidence = &self.body["messages"][owner];
                if !yes(&evidence["candidate"])
                    || evidence["speaker"] != "me"
                    || evidence["canComplete"] != row["existing"]
                    || !seen.insert(existing)
                    || plans.iter().any(|p| {
                        p.existing == Some(existing)
                            || self.open[existing]["title"] == p.title
                            || p.owner == owner
                    })
                {
                    return Err(bad());
                }
                completed.push(Completion { existing, owner });
            }
        }
        Ok(Changes { plans, completed })
    }
}

impl Service {
    pub(super) fn complete_extracted(
        &self,
        batch: &V,
        input: &Input,
        completion: &Completion,
    ) -> Result<()> {
        let original = &input.open[completion.existing];
        let mut t = self.agent_task(s(&original["taskId"]))?;
        let message = &input.messages[completion.owner];
        let id = &message["messageId"];
        check(
            t == *original
                && automatic(&t, &batch["generation"])
                && t["chatId"] == batch["policy"]["chatId"]
                && t["accountKey"] == batch["policy"]["accountKey"]
                && !has(&t["source"]["messageIds"], id),
            "conflict",
            "原待办已变化。",
        )?;
        let ids = t["source"]["messageIds"].as_array_mut().ok_or_else(bad)?;
        if ids.len() >= 50 {
            ids.remove(1);
        }
        ids.push(id.clone());
        // Preserve the exact quote for task details. An inferred completion
        // is not a manual acceptance and never creates a learning sample.
        let summary = "根据你在飞书的回复标记完成。";
        extend(
            &mut t,
            json!({"status":"completed","reason":summary,"updatedAtMs":self.now(),
            "lastProgress":head(s(&message["text"]),320),
            "result":{"summary":summary,"evidence":{"messageIds":[id],"source":"owner_message",
                "atMs":message["createTimeMs"]}}}),
        );
        self.save_task(&t)
    }
}
