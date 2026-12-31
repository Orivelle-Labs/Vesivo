use super::*;

mod verdict;

// One bounded read-only inference per cycle, after regular inbox work. Each
// task can cite just the messages locally retrieved for it. No time horizon.
struct Batch {
    jobs: Vec<V>,
    refs: Vec<V>,
}

fn due(t: &V) -> i64 {
    n(&t["delegationState"]["feedback"]["due"])
}

fn queued(t: &V) -> &[V] {
    items(&t["delegationState"]["feedback"]["queue"])
}

impl Batch {
    fn collect(mut jobs: Vec<V>, now: i64) -> (Option<Self>, Option<i64>) {
        jobs.retain(eligible);
        let Some(first) = jobs.iter().min_by_key(|t| due(t)) else {
            return (None, None);
        };
        if due(first) > now {
            return (None, Some(due(first)));
        }
        let route = origin_route(first);
        let mut next = None;
        let mut batch = Self {
            jobs: vec![],
            refs: vec![],
        };
        for t in jobs {
            let contact = origin_route(&t);
            if due(&t) > now
                || batch.jobs.len() >= TASKS
                || contact["chatId"] != route["chatId"]
                || !topic::same(&contact, &route)
            {
                next = Some(next.unwrap_or(i64::MAX).min(due(&t)));
                continue;
            }
            let mut included = false;
            for e in queued(&t) {
                if !batch.contains(e) {
                    if batch.refs.len() == BATCH {
                        next = Some(now);
                        continue;
                    }
                    batch.refs.push(e.clone());
                }
                included = true;
            }
            if included {
                batch.jobs.push(t);
            }
        }
        batch.refs.sort_by(|a, b| order(a).cmp(&order(b)));
        ((!batch.jobs.is_empty()).then_some(batch), next)
    }

    fn contains(&self, e: &V) -> bool {
        self.refs.iter().any(|x| x["messageId"] == e["messageId"])
    }

    fn input(&self, v: &Service) -> Result<Input> {
        let first = &self.jobs[0];
        let scope = v.feedback_scope(first)?;
        let route = origin_route(first);
        let owner = &v.binding()?["userOpenId"];
        let now = v.now();
        let mut all = v.list_messages(s(&route["chatId"]), None)?;
        all.retain(|m| {
            scope.readable(m, now)
                && topic::same(m, &route)
                && m["msgType"] == "text"
                && !planning::untrusted_instruction(s(&m["text"]))
                && (peer(m, &route) && m["sender"]["id"] != *owner
                    || m["sender"]["id"] == *owner
                        && one_of(&m["source"], &["self_unattributed", "agent_echo"]))
        });
        all.sort_by(|a, b| order(a).cmp(&order(b)));
        let mut tasks = Vec::new();
        for (i, t) in self.jobs.iter().enumerate() {
            check(
                current(v, t, &scope.policy, &route["recipient"])?,
                "permission",
                REVIEW,
            )?;
            let sent = matching::sent_text(v, t, &origin_route(t))?;
            let previous = view::facts(t, &scope, &all, now);
            let mut row = json!({"index":i+1,"atMs":since(t),"title":short(s(&t["title"]),180),
                "goal":short(s(&t["instruction"]),240),"sent":short(&sent,300)});
            if let Some(fact) = view::latest(&previous).filter(|e| e["kind"] != "clue") {
                row["previous"] = selected(fact, &["state", "atMs"]);
                row["previous"]["proof"] = json!(short(s(&fact["proof"]), 180));
            }
            tasks.push(row);
        }
        let mut messages = Vec::new();
        let mut sources = Vec::new();
        let mut speakers = HashMap::new();
        let mut speaker = |m: &V| {
            let size = speakers.len() + 1;
            if m["sender"]["id"] == *owner {
                0
            } else {
                *speakers
                    .entry(s(&m["sender"]["id"]).to_owned())
                    .or_insert(size)
            }
        };
        for e in &self.refs {
            let Some(pos) = all
                .iter()
                .position(|m| evidence::same(e, m) && peer(m, &route))
            else {
                continue;
            };
            let m = &all[pos];
            let mut candidates = Vec::new();
            let mut quoted = Vec::new();
            for (i, t) in self.jobs.iter().enumerate() {
                if n(&m["createTimeMs"]) > since(t)
                    && let Some(entry) = queued(t).iter().find(|r| evidence::same(r, m))
                {
                    if matching::direct(t, m, all.iter()) {
                        quoted.push(i + 1);
                    } else if entry["strength"] == "quote" {
                        continue;
                    }
                    candidates.push(i + 1);
                }
            }
            if candidates.is_empty() {
                continue;
            }
            let context = all[pos.saturating_sub(4)..pos].iter().map(|prior| {
                let cleaned = inbox::model_mentions(s(&prior["text"]),prior,&HashMap::new());
                json!({"from":speaker(prior),"atMs":prior["createTimeMs"],"text":short(&cleaned,132)})
            }).collect::<Vec<_>>();
            let clean = inbox::model_mentions(s(&m["text"]), m, &HashMap::new());
            messages.push(
                json!({"index":messages.len()+1,"atMs":m["createTimeMs"],"from":speaker(m),
                "candidates":candidates,"quoted":quoted,"text":clean,"context":context}),
            );
            sources.push(m.clone());
        }
        let body = json!({"tasks":tasks,"messages":messages});
        Ok(Input {
            policy: scope.policy,
            body,
            sources,
        })
    }

    fn analyze(&mut self, v: &mut Service) -> Result<Vec<(usize, V)>> {
        let mut input = self.input(v)?;
        // Never truncate an incoming message to make the analysis fit. A
        // correction can be the very last sentence. Leave excess rows queued
        // for the next scheduled batch instead of consuming them silently.
        while !input.fits() && input.sources.len() > 1 {
            let last = input.sources.pop().unwrap();
            input.body["messages"].as_array_mut().unwrap().pop();
            self.refs.retain(|e| e["messageId"] != last["messageId"]);
            v.agent.next = Some(v.now() + 1);
        }
        if input.sources.is_empty() {
            return Ok(vec![]);
        }
        let mut answer = V::Null;
        v.analysis_only(|agent| {
            answer = agent.delegation_infer(&input.policy, FEEDBACK_PROMPT, &input.body, &[])?;
            Ok(())
        })?;
        let fresh = self.input(v)?;
        check(
            input.body == fresh.body
                && input.sources == fresh.sources
                && binding(&input.policy) == binding(&fresh.policy),
            "conflict",
            INVALID,
        )?;
        verdict::validate(&self.jobs, &input, &answer)
    }

    fn commit(&self, v: &Service, results: Result<Vec<(usize, V)>>) -> Result<Vec<V>> {
        let failed = results.is_err();
        let rows = results.unwrap_or_default();
        let mut alerts = Vec::new();
        v.agent_tx(|| {
            for (i, job) in self.jobs.iter().enumerate() {
                let mut t = v.agent_task(s(&job["taskId"]))?;
                if !eligible(&t) || t["accountKey"] != job["accountKey"] {
                    continue;
                }
                if !queued(&t).iter().any(|e| self.contains(e)) {
                    continue;
                }
                let f = &mut t["delegationState"]["feedback"];
                let stale = f["items"] != job["delegationState"]["feedback"]["items"];
                if let Some(queue) = f["queue"].as_array_mut() {
                    queue.retain(|e| !self.contains(e));
                }
                if items(&f["queue"]).is_empty() {
                    remove(f, &["due", "queue"]);
                } else {
                    f["due"] = json!(v.now());
                }
                if failed || stale {
                    f["error"] = json!(true);
                    remove(f, &["cursor"]);
                } else {
                    let mut entries = items(&f["items"]).to_vec();
                    let mut alert = None;
                    for (_, row) in rows.iter().filter(|(index, _)| *index == i) {
                        entries.retain(|e| e["messageId"] != row["messageId"]);
                        entries.push(row.clone());
                        if row["kind"] != "clue" {
                            alert = Some(if one_of(&row["state"], &["blocked", "question"]) {
                                "attention"
                            } else {
                                "progress"
                            });
                        }
                    }
                    entries.sort_by(|a, b| order(a).cmp(&order(b)));
                    f["items"] = V::Array(entries);
                    if let Some(kind) = alert {
                        alerts.push(json!({"taskId":t["taskId"],"kind":kind,"feedback":true}));
                    }
                }
                inc(&mut t, "informationVersion", 1);
                v.save_task(&t)?;
            }
            Ok(())
        })?;
        Ok(alerts)
    }
}

struct Input {
    policy: V,
    body: V,
    sources: Vec<V>,
}

impl Input {
    fn fits(&self) -> bool {
        json!({"messages":[{"role":"system","content":FEEDBACK_PROMPT},
            {"role":"user","content":self.body.to_string()}],"tools":[]})
        .to_string()
        .len()
            <= MODEL_BYTES
    }
}

impl Service {
    pub(in crate::agent) fn tick_feedback(&mut self, account: &str, jobs: Vec<V>) -> Result<()> {
        if jobs.is_empty() || !planning::ready(self, account)? {
            return Ok(());
        }
        let (batch, next) = Batch::collect(jobs, self.now());
        if let Some(next) = next {
            self.agent.next = Some(
                self.agent
                    .next
                    .unwrap_or(i64::MAX)
                    .min(next.max(self.now() + 1)),
            );
        }
        let Some(mut batch) = batch else {
            return Ok(());
        };
        let results = batch.analyze(self);
        let alerts = batch.commit(self, results)?;
        if alerts.is_empty() {
            return self.changed();
        }
        for alert in alerts {
            self.agent.delegation_alert.replace(Some(alert));
            let result = self.changed();
            self.agent.delegation_alert.take();
            result?;
        }
        Ok(())
    }
}
