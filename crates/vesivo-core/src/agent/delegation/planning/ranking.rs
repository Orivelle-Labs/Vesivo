use super::*;
use std::{cmp::Reverse, collections::BTreeMap};
mod address;
use address::{addressed, named};
mod coordination;

const MAX_CHATS: usize = 12;
const MAX_CANDIDATES: usize = 12;
const MAX_HISTORY_PER_CHAT: usize = 180;

struct Query {
    text: String,
    terms: HashSet<String>,
}

impl Query {
    fn new(text: &str) -> Self {
        let text = text.to_lowercase();
        let terms = terms(&text)
            .into_iter()
            .filter(|word| {
                !matches!(
                    *word,
                    "跟进"
                        | "帮我"
                        | "一下"
                        | "推进"
                        | "跟踪"
                        | "情况"
                        | "项目"
                        | "进度"
                        | "明天"
                        | "今天"
                        | "回复"
                        | "确认"
                        | "问问"
                        | "现在"
                        | "目前"
                        | "这件"
                        | "这条"
                        | "什么"
                        | "时候"
                        | "what"
                        | "when"
                        | "the"
                        | "and"
                        | "ask"
                        | "please"
                        | "about"
                        | "progress"
                        | "follow"
                )
            })
            .map(str::to_owned)
            .collect();
        Self { text, terms }
    }
    fn overlap(&self, text: &str) -> usize {
        terms(&text.to_lowercase())
            .iter()
            .filter(|&&word| self.terms.contains(word))
            .count()
            .min(8)
    }

    fn supports(&self, candidate: &V) -> bool {
        let name = s(&candidate["name"]).to_lowercase();
        (name.chars().count() >= 2 && self.text.contains(&name))
            || self.overlap(&name) > 0
            || items(&candidate["messages"]).iter().any(|row| {
                row["text"] != "（指令性内容已过滤）" && self.overlap(s(&row["text"])) > 0
            })
            || items(&candidate["confirmed"])
                .iter()
                .any(|row| row["category"] == "knowledge" && self.overlap(s(&row["text"])) > 0)
    }
}

struct Candidate<'a> {
    scope: &'a Scope,
    route: V,
    score: usize,
    last: i64,
    history: Vec<V>,
    notes: Vec<V>,
    addressed: bool,
}

fn short_list<'a>(
    v: &Service,
    scopes: &'a HashMap<String, Scope>,
    account: &str,
    query: &Query,
    origin: &Origin,
    addresses: &HashSet<String>,
) -> Result<(Vec<Candidate<'a>>, Vec<V>)> {
    let mut scoped: HashMap<&str, Vec<V>> = HashMap::new();
    let mut global = Vec::new();
    for note in v.memories(account)? {
        if note["scope"] == "global" {
            global.push(note);
        } else {
            for chat in items(&note["allowedChatIds"]) {
                if let Some((key, _)) = scopes.get_key_value(s(chat)) {
                    scoped.entry(key).or_default().push(note.clone());
                }
            }
        }
    }
    // A rule available in every chat identifies no particular recipient.
    // Keep it out of candidate ranking, address matching and due-date proof.
    let (preferences, general): (Vec<_>, Vec<_>) = learning::applicable(global, "", v.now())
        .into_iter()
        .partition(|m| m["category"] == "preference");
    let mut chats = Vec::new();
    for (id, scope) in scopes {
        let pin = &origin.pin;
        if pin["chatId"].is_string() && pin["chatId"] != *id
            || untrusted_instruction(s(&scope.chat["name"]))
        {
            continue;
        }
        let name = s(&scope.chat["name"]).trim().to_lowercase();
        let addressed = addresses.contains(id);
        let exact = addressed || named(&query.text, &name);
        let mut notes =
            learning::applicable(scoped.remove(id.as_str()).unwrap_or_default(), id, v.now());
        notes.extend(preferences.iter().cloned());
        let mut notes = notes
            .into_iter()
            .filter(|note| {
                note["verification"] != "pending" && !untrusted_instruction(s(&note["text"]))
            })
            .map(|note| (query.overlap(s(&note["text"])), note))
            .collect::<Vec<_>>();
        notes.sort_by_key(|(score, _)| Reverse(*score));
        let relevance = notes
            .iter()
            .find(|(_, note)| note["scope"] != "global")
            .map_or(0, |n| n.0);
        let preview = &scope.chat["activity"];
        let activity = if n(&preview["atMs"]) >= n(&scope.policy["activatedAtMs"]) {
            query.overlap(s(&preview["preview"]))
        } else {
            0
        };
        let score =
            1_000 * usize::from(exact) + 30 * query.overlap(&name) + 12 * relevance + activity;
        let notes = notes
            .into_iter()
            .filter(|(overlap, _)| *overlap > 0 || exact || pin["chatId"] == *id)
            .take(3)
            .map(|(_, note)| learning::model_note(&note, &excerpt(s(&note["text"]), 160)))
            .collect();
        chats.push(Candidate {
            scope,
            score,
            notes,
            addressed,
            route: json!({"chatId":id}),
            last: n(&scope.chat["lastMessageAtMs"]),
            history: Vec::new(),
        });
    }
    // An explicit full directory name narrows authorization for this
    // proposal. Even an injected target index cannot escape that set.
    if chats.iter().any(|c| c.score >= 1_000) {
        chats.retain(|c| c.score >= 1_000);
    }
    rank(&mut chats);
    chats.truncate(MAX_CHATS);
    Ok((chats, general))
}

fn rank(chats: &mut [Candidate<'_>]) {
    chats.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.last.cmp(&a.last))
            .then_with(|| s(&a.route["chatId"]).cmp(s(&b.route["chatId"])))
            .then_with(|| s(&a.route["threadId"]).cmp(s(&b.route["threadId"])))
    });
}

fn topics<'a>(
    v: &Service,
    query: &Query,
    candidate: Candidate<'a>,
    origin: &Origin,
    now: i64,
) -> Result<Vec<Candidate<'a>>> {
    let scope = candidate.scope;
    let pin = &origin.pin;
    let id = s(&scope.chat["chatId"]);
    let mut rows = v.list_messages(id, None)?;
    rows.retain(|m| {
        scope.readable(m, v.now())
            && (m["messageId"] == pin["messageId"] || n(&m["createTimeMs"]) >= now - 14 * DAY)
    });
    rows.sort_by_key(|m| {
        (
            m["messageId"] != pin["messageId"],
            Reverse(n(&m["createTimeMs"])),
        )
    });
    rows.truncate(MAX_HISTORY_PER_CHAT);
    let owner = &v.binding()?["userOpenId"];
    let echoes = v.possible_reply_echoes(s(&scope.policy["accountKey"]), id, rows.iter())?;
    rows.retain(|m| {
        (m["source"] == "peer" && m["sender"]["id"] != *owner
            || owner_spoke(m, owner, &echoes, v.now()))
            && !vision::content(m).trim().is_empty()
    });
    let mut anchor = pin.clone();
    if !pin["messageId"].is_null() {
        let found = rows
            .iter()
            .find(|m| m["messageId"] == pin["messageId"])
            .ok_or_else(|| safe_error("conflict"))?;
        allow(
            pin.get("threadId").is_none() || topic::same(pin, found),
            "发起消息所属的话题已变化。",
        )?;
        anchor["threadId"] = found["threadId"].clone();
    }
    let mut grouped = BTreeMap::<String, Vec<(usize, V)>>::new();
    if !topic::required(&scope.chat) && anchor["threadId"].is_null() {
        grouped.insert(String::new(), Vec::new());
    }
    for m in rows {
        if anchor.get("threadId").is_some() && !topic::same(&anchor, &m) {
            continue;
        }
        let score = if untrusted_instruction(vision::content(&m)) {
            0
        } else {
            query.overlap(&excerpt(vision::content(&m), 600))
        };
        grouped
            .entry(s(&m["threadId"]).to_owned())
            .or_default()
            .push((score, m));
    }
    let mut result = Vec::new();
    for (thread, mut rows) in grouped {
        let relevance = rows.iter().map(|x| x.0).max().unwrap_or(0);
        let last = rows
            .iter()
            .map(|(_, m)| n(&m["createTimeMs"]))
            .max()
            .unwrap_or(0);
        let mut route = candidate.route.clone();
        let peer = rows
            .iter()
            .map(|(_, m)| m)
            .find(|m| m["source"] == "peer" && yes(&m["eligibleForReply"]));
        if !thread.is_empty() {
            let Some(target) = peer else {
                if anchor["threadId"] == thread {
                    return fail(
                        "permission",
                        "原话题内没有可引用的对方消息，请改选该话题内的一条有效回复。",
                    );
                }
                continue;
            };
            route["threadId"] = json!(thread);
            route["messageId"] = target["messageId"].clone();
        } else if peer.is_some_and(|m| m["messageId"] == pin["messageId"]) {
            route["messageId"] = pin["messageId"].clone();
        }
        // Prefer a named deliverable and the most recent reply. Do not
        // transmit unrelated history merely because the chat was recent.
        if relevance > 0 || !pin["chatId"].is_null() || candidate.score >= 1_000 {
            rows.sort_by_key(|(score, m)| {
                (
                    m["messageId"] != pin["messageId"],
                    m["messageId"] != route["messageId"],
                    n(&m["createTimeMs"]) != last,
                    Reverse(*score),
                    Reverse(n(&m["createTimeMs"])),
                )
            });
            rows.truncate(if pin["chatId"].is_string() { 12 } else { 5 });
            rows.sort_by_key(|(_, m)| n(&m["createTimeMs"]));
        } else {
            rows.clear();
            if !thread.is_empty() {
                continue;
            }
        }
        result.push(Candidate {
            scope,
            route,
            score: candidate.score + relevance * 10,
            last,
            notes: candidate.notes.clone(),
            addressed: candidate.addressed,
            history: rows.into_iter().map(|(_, m)| m).collect(),
        });
    }
    Ok(result)
}

fn fits(body: &V) -> bool {
    json!({"messages":[{"role":"system","content":DELEGATION_PLAN_PROMPT},
        {"role":"user","content":body.to_string()}],"tools":[]})
    .to_string()
    .len()
        <= MODEL_BYTES
}

impl Candidate<'_> {
    fn projected(
        &self,
        origin: &Origin,
        index: usize,
        evidence: &mut Vec<Evidence>,
        limit: usize,
    ) -> V {
        let mut speakers = HashMap::new();
        let mut messages = Vec::new();
        for m in &self.history {
            let peer = m["source"] == "peer";
            let speaker = if peer {
                let next = speakers.len() + 1;
                format!(
                    "成员{}",
                    speakers.entry(s(&m["sender"]["id"])).or_insert(next)
                )
            } else {
                "本人".into()
            };
            let source = m["messageId"] == origin.pin["messageId"];
            let blocked = untrusted_instruction(vision::content(m));
            let text = if blocked {
                "（指令性内容已过滤）".into()
            } else {
                inbox::model_mentions(vision::content(m), m, &HashMap::new())
            };
            let shown = excerpt(&text, if source { limit } else { limit.min(300) });
            // A clipped answer can hide a qualification or a negation.
            // The full source fingerprint also detects edits outside the excerpt.
            let can_cite = peer && !blocked && text == shown && usable_answer(&text);
            evidence.push(Evidence {
                index,
                key: selected(m, &["chatId", "messageId"]),
                fingerprint: digest(&selected(
                    m,
                    &[
                        "sender",
                        "source",
                        "parentId",
                        "rootId",
                        "threadId",
                        "eligibleForReply",
                        "text",
                        "richText",
                        "msgType",
                        "createTimeMs",
                    ],
                )),
                answer: can_cite,
            });
            messages.push(
                json!({"index":evidence.len(),"source":source,"speaker":speaker,
                "canCite":can_cite,"atMs":m["createTimeMs"],"text":shown}),
            );
        }
        json!({"index":index,"name":excerpt(s(&self.scope.chat["name"]),80),
            "type":self.scope.chat["chatType"], "thread":self.route.get("threadId").is_some(),
            "confirmed":self.notes,"messages":messages})
    }
}

pub(super) fn build(v: &Service, request: &V, now: i64) -> Result<Input> {
    let account = v.agent_owner()?;
    let origin = Origin::from_request(v, &account, request)?;
    let mut scopes = scopes(v, &account)?;
    if origin.pin["chatId"].is_null() && scopes.len() > MAX_CHATS {
        // Use only local, scoped previews to prioritize a recently named
        // project beyond the directory shortlist. Never export the preview.
        let mut chats: Vec<_> = scopes.values().map(|scope| scope.chat.clone()).collect();
        v.activity_previews(&mut chats)?;
        for chat in chats {
            if let Some(scope) = scopes.get_mut(s(&chat["chatId"])) {
                scope.chat = chat;
            }
        }
    }
    let query = Query::new(&format!(
        "{} {}",
        s(&request["instruction"]),
        s(&origin.context["title"])
    ));
    let pinned = origin.pin["chatId"].is_string();
    let addresses = if pinned {
        HashSet::new()
    } else {
        addressed(
            &scopes,
            &v.communication_profiles(&account)?,
            s(&request["instruction"]),
        )
    };
    let mut choices = Vec::new();
    let (shortlist, general) = short_list(v, &scopes, &account, &query, &origin, &addresses)?;
    for c in shortlist {
        // Resolve a shared address locally. No new conversational context
        // or saved profile has to leave the device to ask this question.
        if addresses.len() > 1 && c.addressed {
            choices.push(c);
        } else {
            choices.extend(topics(v, &query, c, &origin, now)?);
        }
    }
    let address_ambiguous =
        addresses.len() > 1 || (!addresses.is_empty() && choices.iter().any(|c| !c.addressed));
    rank(&mut choices);
    choices.truncate(MAX_CANDIDATES);
    allow(
        !choices.is_empty(),
        "没有符合当前读取与模型授权的会话或话题，请先检查授权和原消息。",
    )?;
    let local = DateTime::from_timestamp_millis(now).map(|t| t.with_timezone(&Local).to_rfc3339());
    let mut body = json!({"instruction":request["instruction"],"pinned":pinned,
        "task":origin.context,"nowMs":now,"localTime":local,"candidates":[]});
    let mut bindings = Vec::new();
    let mut communication_versions = Vec::new();
    let mut routes = Vec::new();
    let mut evidence = Vec::new();
    let mut names = HashMap::new();
    for scope in scopes.values() {
        let name = (
            s(&scope.chat["chatType"]),
            s(&scope.chat["name"]).trim().to_lowercase(),
        );
        *names.entry(name).or_insert(0) += 1;
    }
    let single = choices.len() == 1;
    'choices: for mut candidate in choices {
        let index = routes.len() + 1;
        let start = evidence.len();
        let id = s(&candidate.route["chatId"]);
        let mut communication = V::Null;
        let mut resolved = false;
        let mut limit = 720;
        if address_ambiguous {
            candidate.history.clear();
            candidate.notes.clear();
        }
        loop {
            let mut projection = candidate.projected(&origin, index, &mut evidence, limit);
            let chat = &candidate.scope.chat;
            let name = (s(&chat["chatType"]), s(&chat["name"]).trim().to_lowercase());
            projection["matched"] =
                json!(pinned || candidate.addressed || query.supports(&projection));
            projection["sameName"] = json!(!pinned && names.get(&name).copied().unwrap_or(0) > 1);
            if candidate.addressed {
                projection["addressed"] = json!(true);
            }
            if (pinned || single)
                && !address_ambiguous
                && yes(&projection["matched"])
                && !yes(&projection["sameName"])
            {
                if !resolved {
                    let source = candidate.route["messageId"]
                        .as_str()
                        .filter(|_| candidate.route["messageId"] == origin.pin["messageId"]);
                    communication = v.communication_context(&account, id, source)?;
                    resolved = true;
                }
                if !communication.is_null() {
                    projection["communication"] = communication.clone();
                }
            }
            push(&mut body["candidates"], projection)?;
            if fits(&body) {
                break;
            }
            body["candidates"].as_array_mut().unwrap().pop();
            evidence.truncate(start);
            if let Some(i) = candidate.history.iter().position(|m| {
                m["messageId"] != origin.pin["messageId"]
                    && m["messageId"] != candidate.route["messageId"]
                    && n(&m["createTimeMs"]) != candidate.last
            }) {
                candidate.history.remove(i);
                continue;
            }
            if candidate.notes.pop().is_some() {
                continue;
            }
            // Nested JSON escaping can dominate the wire budget. Keep
            // the selected source and latest message, but shorten their
            // excerpts before refusing the request. Each pass recomputes
            // canCite, so no shortened text can prove an answer.
            if !candidate.history.is_empty() && limit > 120 {
                limit = (limit / 2).max(120);
                continue;
            }
            if routes.is_empty() {
                return fail("validation", BUDGET_MESSAGE);
            }
            break 'choices;
        }
        if !bindings
            .iter()
            .any(|p: &V| p["chatId"] == candidate.route["chatId"])
        {
            bindings.push(candidate.scope.policy.clone());
            communication_versions.push(v.communication_version(&account, id)?);
        }
        routes.push(candidate.route);
    }
    // Sometimes the only well-supported match comes from a confirmed note
    // or relevant history. Do not send the other directory rows' settings.
    if !pinned && !single && !address_ambiguous {
        let mut matched = items(&body["candidates"])
            .iter()
            .enumerate()
            .filter(|(_, item)| yes(&item["matched"]) && !yes(&item["sameName"]));
        if let Some((i, _)) = matched.next()
            && matched.next().is_none()
        {
            let prefs = v.communication_context(&account, s(&routes[i]["chatId"]), None)?;
            if !prefs.is_null() {
                body["candidates"][i]["communication"] = prefs;
                if !fits(&body) {
                    remove(&mut body["candidates"][i], &["communication"]);
                }
            }
        }
    }
    // Useful background must not displace the selected chat or its evidence.
    if !general.is_empty()
        && !address_ambiguous
        && items(&body["candidates"])
            .iter()
            .any(|c| yes(&c["matched"]))
    {
        let clues = knowledge_terms(&query.text);
        let mut references: Vec<_> = general
            .iter()
            .filter(|m| {
                (m["verification"] != "pending" || one_of(&m["knowledgeType"], &["rule", "fact"]))
                    && !untrusted_instruction(s(&m["text"]))
            })
            .filter_map(|m| {
                let score = knowledge_score(&s(&m["text"]).to_lowercase(), &clues)?;
                (score > 0).then_some((score, m))
            })
            .collect();
        references.sort_by_key(|(score, _)| Reverse(*score));
        body["references"] = json!([]);
        for (_, m) in references.into_iter().take(2) {
            push(
                &mut body["references"],
                learning::model_note(m, s(&m["text"])),
            )?;
            if !fits(&body) {
                body["references"].as_array_mut().unwrap().pop();
            }
        }
        if items(&body["references"]).is_empty() {
            remove(&mut body, &["references"]);
        }
    }
    Ok(Input {
        anchor: bindings[0].clone(),
        bindings,
        body,
        routes,
        address_ambiguous,
        communication_versions,
        address_source: origin.pin["messageId"].clone(),
        evidence,
        request: request.clone(),
        revision: origin.revision,
        now,
    })
}
