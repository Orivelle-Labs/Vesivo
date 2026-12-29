//! Expand only explicit event edges. No nearest-neighbour search, cross-topic
//! joins or remote fetches. Local IDs/hashes never enter the model payload.
use super::*;

const CHAIN_DEPTH: usize = 6;
const MAX_CONTEXT: usize = 10;

pub(super) fn image_allowed(cfg: &V, m: &V) -> bool {
    yes(&cfg["includeImages"])
        && cfg["imagesSince"]
            .as_i64()
            .is_some_and(|at| n(&m["createTimeMs"]) >= at)
        && m["source"] == "peer"
        && images::available(m)
}

pub(super) fn text<'a>(cfg: &V, m: &'a V) -> Option<&'a str> {
    experience::message_text(m).or_else(|| image_allowed(cfg, m).then(|| vision::content(m)))
}

pub(super) fn task_refs(task: &V) -> impl Iterator<Item = &V> {
    items(&task["source"]["messageIds"])
        .iter()
        .chain(items(&task["contextMessageIds"]))
        .filter(|id| stable_id(id))
        .take(74)
}

impl Service {
    pub(super) fn learning_parents(
        &self,
        chat: &str,
        known: &mut HashMap<String, V>,
        since: i64,
        through: i64,
    ) -> Result<()> {
        let mut missing = HashSet::new();
        for _ in 0..CHAIN_DEPTH {
            let parents: HashSet<&str> = known
                .values()
                .filter_map(|m| m["parentId"].as_str())
                .filter(|id| {
                    id.starts_with("om_") && !known.contains_key(*id) && !missing.contains(*id)
                })
                .collect();
            if parents.is_empty() {
                break;
            }
            let rows = self.list_messages(chat, Some(&json!(parents)))?;
            missing.extend(parents.into_iter().map(str::to_owned));
            for m in rows {
                if m["chatId"] == chat
                    && usable(&m, since)
                    && n(&m["createTimeMs"]) <= through
                    && n(&m["firstSeenMs"]) <= through
                {
                    known.insert(s(&m["messageId"]).to_owned(), m);
                }
            }
        }
        Ok(())
    }
}

pub(super) struct Context<'a> {
    pub cfg: &'a V,
    pub known: &'a HashMap<String, V>,
    pub echoes: &'a HashSet<String>,
    pub owner: &'a str,
}

impl<'a> Context<'a> {
    pub(super) fn usable(&self, m: &V) -> bool {
        let id = s(&m["sender"]["id"]);
        m["sender"]["type"] == "user"
            && !id.is_empty()
            && text(self.cfg, m).is_some()
            && (m["source"] == "peer" && id != self.owner
                || manual_message(m, self.owner) && !self.echoes.contains(s(&m["messageId"])))
    }

    fn chain(&self, first: &'a V) -> Vec<&'a V> {
        let mut current = first;
        let mut chain = vec![];
        for _ in 0..CHAIN_DEPTH {
            let Some(m) = self.known.get(s(&current["parentId"])) else {
                break;
            };
            if !self.usable(m)
                || !topic::same(m, first)
                || n(&m["createTimeMs"]) >= n(&current["createTimeMs"])
            {
                break;
            }
            chain.push(m);
            current = m;
        }
        chain
    }

    pub fn gather(&self, row: &mut V, related: &V, task: &V) {
        let mut context = Vec::new();
        let mut incoming = None;
        match s(&row["source"]) {
            "manual" => {
                let Some(me) = self.known.get(s(&row["ref"])) else {
                    return;
                };
                if row["sample"]["incoming"].is_string() {
                    incoming = self.known.get(s(related));
                    if let Some(peer) = incoming {
                        context.extend(self.chain(peer));
                    }
                } else if !s(&me["parentId"]).is_empty() {
                    // An owner may reply to their own earlier explanation.
                    // Require a continuous chain back to a real request.
                    let chain = self.chain(me);
                    if let Some(peer) = chain.iter().find(|m| m["source"] == "peer") {
                        incoming = Some(*peer);
                        row["paired"] = peer["messageId"].clone();
                        row["sample"]["incoming"] =
                            json!(experience::sample_text(text(self.cfg, peer).unwrap(), 300));
                        row["sample"]
                            .as_object_mut()
                            .unwrap()
                            .remove("preferenceOnly");
                        context.extend(chain.into_iter().filter(|m| Some(*m) != incoming));
                    }
                }
            }
            "edit" => {
                incoming = self.known.get(s(&row["requestId"]));
                if let Some(peer) = incoming {
                    context.extend(self.chain(peer));
                }
            }
            "outcome" => {
                for id in task_refs(task) {
                    if let Some(m) = self.known.get(s(id))
                        && topic::same(m, row)
                        && self.usable(m)
                        && n(&m["createTimeMs"]) <= n(&row["at"])
                    {
                        context.push(m);
                        context.extend(self.chain(m));
                    }
                }
            }
            _ => return,
        }
        let owner_msg = (row["source"] == "manual")
            .then(|| self.known.get(s(&row["ref"])))
            .flatten();
        if incoming.is_some() || owner_msg.is_some() {
            row["anchors"] = json!(
                [incoming, owner_msg]
                    .into_iter()
                    .flatten()
                    .map(|m| digest(&json!([images::image_hash(m), experience::message_text(m)])))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(m) = incoming
            && image_allowed(self.cfg, m)
        {
            attach_image(row, m);
        }
        context.sort_by_key(|m| (n(&m["createTimeMs"]), s(&m["messageId"])));
        context.dedup_by_key(|m| s(&m["messageId"]));
        // Never silently drop the first symptom when a long issue changes hands.
        if context.len() > MAX_CONTEXT {
            context.drain(1..context.len() - MAX_CONTEXT + 1);
            row["sample"]["contextTruncated"] = json!(true);
        }
        let mut actors = Vec::new();
        let mut rows = Vec::new();
        let mut sources = Vec::new();
        let mut remaining = 6_300usize;
        for m in context {
            let speaker = if m["source"] == "peer" {
                let id = &m["sender"]["id"];
                let i = actors.iter().position(|x| *x == id).unwrap_or_else(|| {
                    actors.push(id);
                    actors.len() - 1
                });
                format!("对方{}", i + 1)
            } else {
                "本人".to_owned()
            };
            let original = text(self.cfg, m).unwrap();
            let value = experience::sample_text(original, 320);
            let mut line = json!({"speaker":speaker,"text":value});
            if value.len() < original.len() {
                line["truncated"] = json!(true);
            }
            let bytes = json!(line.to_string()).to_string().len() + 1;
            if bytes > remaining {
                row["sample"]["contextTruncated"] = json!(true);
                break;
            }
            remaining -= bytes;
            if image_allowed(self.cfg, m) {
                attach_image(row, m);
            }
            sources.push(json!({"id":m["messageId"],"hash":images::image_hash(m)}));
            rows.push(line);
        }
        if !rows.is_empty() {
            row["sample"]["context"] = V::Array(rows);
            row["contextSources"] = V::Array(sources);
        }
    }
}

/// A proposal must not show a newly arrived reply or a different task
/// revision as its original source. Persist references and hashes only.
pub(super) fn citation(row: &V, through: i64) -> V {
    let mut projection = row["sample"].clone();
    // Each feedback row has an independent digest, so one deletion doesn't
    // remove the other verified rows from the owner's review.
    projection.as_object_mut().unwrap().remove("feedback");
    let mut out = json!({"ref":row["ref"],"through":through,"hash":digest(&projection)});
    for key in [
        "contextSources",
        "imageRefs",
        "feedbackSources",
        "paired",
        "requestId",
        "anchors",
    ] {
        if let Some(v) = row.get(key) {
            out[key] = v.clone();
        }
    }
    out
}

pub(super) fn merge_citations(source: &mut V, other: &V) {
    if source["type"] != "scheduled" || other["type"] != "scheduled" {
        return;
    }
    let mut rows = Vec::new();
    for id in items(&source["messageIds"]) {
        if let Some(row) = items(&other["citations"])
            .iter()
            .chain(items(&source["citations"]))
            .find(|row| row["ref"] == *id)
        {
            rows.push(row.clone());
        }
    }
    if !rows.is_empty() {
        source["citations"] = V::Array(rows);
    }
}
