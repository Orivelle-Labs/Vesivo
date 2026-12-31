//! The same encoder is used in the coordinator and the credential-owning
//! native process. Send only the shared category, temporary indices, confirmed
//! text and approved knowledge metadata. Never include source identifiers.
use super::*;
use std::collections::{BTreeMap, VecDeque};

pub const MEMORY_ORGANIZATION_PROMPT: &str = include_str!("prompt.txt");
// Two blocks must fit in one call. Reserve the larger of the two envelopes.
const HALF_ROWS: usize = crate::LEARNING_BATCH_LIMIT / 2;
const ENVELOPE_BYTES: usize = r#"{"category":"preference","memories":[]}"#.len();
const HALF_BYTES: usize = (MODEL_BYTES - MEMORY_ORGANIZATION_PROMPT.len() - ENVELOPE_BYTES) / 2;

pub fn memory_organization_weekly_slot(now: i64, hour: u32, weekday: u32) -> Option<i64> {
    crate::learning::slots(now, hour, weekday)
        .ok()
        .map(|(_, slot)| slot)
}

// Application ranges are sets. A common source chat or one overlapping chat
// must never turn two different authorizations into a single broader one.
pub(super) fn partition(m: &V) -> String {
    let global = m["scope"] == "global";
    let mut chats = if global {
        vec![]
    } else {
        items(&m["allowedChatIds"])
            .iter()
            .map(s)
            .collect::<Vec<_>>()
    };
    chats.sort_unstable();
    json!([m["category"], global, chats, m["expiresAtMs"]]).to_string()
}

fn model_row(note: &V, index: usize) -> V {
    let mut out = json!({"index":index,"text":note["text"]});
    crate::learning::project_knowledge(note, &mut out);
    out
}

pub fn memory_organization_input(
    account: &str,
    memories: &[V],
    ids: &[V],
    now: i64,
) -> Option<String> {
    if account.is_empty() || !(2..=HALF_ROWS * 2).contains(&ids.len()) {
        return None;
    }
    let mut bucket = None;
    let mut inputs = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        if !stable_id(id) || ids[..i].contains(id) {
            return None;
        }
        let mut matching = memories.iter().filter(|m| m["memoryId"] == *id);
        let note = matching.next()?;
        if matching.next().is_some() || !eligible(note, account, now) {
            return None;
        }
        let scope = partition(note);
        if bucket.as_ref().is_some_and(|(key, _)| key != &scope) {
            return None;
        }
        bucket = Some((scope, &note["category"]));
        inputs.push(model_row(note, i));
    }
    let (_, category) = bucket?;
    let content = json!({"category":category,"memories":inputs}).to_string();
    (content.len() + MEMORY_ORGANIZATION_PROMPT.len() <= MODEL_BYTES).then_some(content)
}

// Split by category, permissions and expiry. Compare each pair of blocks so
// that a paraphrase on the last page can match the first page. Store blocks,
// not their Cartesian product, and materialize one input per coordinator turn.
struct Bucket {
    blocks: Vec<Vec<V>>,
    left: usize,
    right: usize,
}

#[derive(Default)]
pub(super) struct Plan {
    buckets: VecDeque<Bucket>,
    pub count: usize,
}
impl Plan {
    pub(super) fn new(memories: &[V], rows: &Index<'_>, kept: &[Group]) -> Self {
        let mut buckets: BTreeMap<String, Vec<&V>> = BTreeMap::new();
        for note in memories {
            if rows.contains_key(s(&note["memoryId"])) {
                buckets.entry(partition(note)).or_default().push(note);
            }
        }
        let mut plan = Self::default();
        for bucket in buckets.into_values().filter(|b| b.len() > 1) {
            if bucket.len() == 2 && kept.iter().any(|g| g.includes(bucket[0], bucket[1])) {
                continue;
            }
            let mut blocks = vec![Vec::new()];
            let mut bytes = 0;
            for note in bucket {
                // JSON quoting may expand the body. Include the per-row
                // envelope and separators when determining the byte budget.
                let weight = model_row(note, HALF_ROWS * 2 - 1).to_string().len() + 1;
                if bytes + weight > HALF_BYTES || blocks.last().unwrap().len() == HALF_ROWS {
                    blocks.push(Vec::new());
                    bytes = 0;
                }
                blocks.last_mut().unwrap().push(note["memoryId"].clone());
                bytes += weight;
            }
            let n = blocks.len();
            plan.count += (n * (n - 1) / 2).max(1);
            plan.buckets.push_back(Bucket {
                blocks,
                left: 0,
                right: usize::from(n > 1),
            });
        }
        plan
    }

    pub(super) fn next(&mut self) -> Option<Vec<V>> {
        let b = self.buckets.front_mut()?;
        let mut ids = b.blocks[b.left].clone();
        if b.right != b.left {
            ids.extend_from_slice(&b.blocks[b.right]);
        }
        b.right += 1;
        if b.right >= b.blocks.len() {
            b.left += 1;
            b.right = b.left + 1;
            if b.right >= b.blocks.len() {
                self.buckets.pop_front();
            }
        }
        Some(ids)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    groups: Vec<Proposed>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Proposed {
    indices: [usize; 2],
    kind: Kind,
    title: String,
    suggested_text: Option<String>,
}

pub(super) fn decode(content: &str, ids: &[V], rows: &Index<'_>) -> Result<Vec<Group>> {
    let invalid = || Error::new("protocol", "整理结果格式无效，请重新整理。");
    let response: Output = serde_json::from_str(content).map_err(|_| invalid())?;
    let mut used = HashSet::new();
    let mut groups = Vec::new();
    for item in response.groups {
        let [a, b] = item.indices;
        if !used.insert(a) || !used.insert(b) || a >= ids.len() || b >= ids.len() {
            return Err(invalid());
        }
        let first = *rows.get(s(&ids[a.min(b)])).ok_or_else(invalid)?;
        let second = *rows.get(s(&ids[a.max(b)])).ok_or_else(invalid)?;
        let title = item.title.trim();
        if !text(&json!(title), 120) || title.contains(['\n', '\r', '\t']) {
            return Err(invalid());
        }
        let draft = match (item.kind, item.suggested_text) {
            (Kind::Conflict, None) => None,
            (Kind::Duplicate | Kind::Complement, Some(body)) if text(&json!(body.trim()), 2000) => {
                let text = if first["category"] == "knowledge" {
                    learning::knowledge_prose(&body)
                } else {
                    body.trim()
                };
                Some(text.to_owned())
            }
            _ => return Err(invalid()),
        };
        groups.push(Group::proposed(
            item.kind,
            [first, second],
            title.to_owned(),
            draft,
            false,
        ));
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_knowledge_drafts_drop_redundant_generated_headings() {
        let draft = "规则　报销系统\n报销系统由供应商维护。";
        let response = json!({"groups":[{"indices":[0,1],"kind":"duplicate",
            "title":"报销系统","suggestedText":draft}]})
        .to_string();
        for (category, expected) in [
            ("knowledge", "报销系统由供应商维护。"),
            ("preference", draft),
        ] {
            let a = json!({"memoryId":"a","category":category});
            let b = json!({"memoryId":"b","category":category});
            let rows = Index::from([("a", &a), ("b", &b)]);
            let decoded = decode(&response, &[json!("a"), json!("b")], &rows).unwrap();
            assert_eq!(decoded[0].suggested_text.as_deref(), Some(expected));
        }
    }

    #[test]
    fn batch_category_is_counted_in_the_exact_model_byte_limit() {
        for (category, kind) in [("preference", "owner_preference"), ("knowledge", "fact")] {
            let mut notes: Vec<_> = (0..12).map(|i| json!({
                "memoryId":format!("m{i}"),"accountKey":"owner","trust":"owner",
                "kind":kind,"category":category,"chatId":"oc_work","allowedChatIds":["oc_work"],
                "expiresAtMs":null,"text":"x"
            })).collect();
            let ids: Vec<_> = notes.iter().map(|m| m["memoryId"].clone()).collect();
            let input = |rows: &[V]| memory_organization_input("owner", rows, &ids, 1);
            let mut remaining =
                MODEL_BYTES - MEMORY_ORGANIZATION_PROMPT.len() - input(&notes).unwrap().len();
            for row in &mut notes {
                let add = remaining.min(1999);
                row["text"] = json!("x".repeat(1 + add));
                remaining -= add;
            }
            let body = input(&notes).unwrap();
            assert_eq!(body.len() + MEMORY_ORGANIZATION_PROMPT.len(), MODEL_BYTES);
            assert_eq!(parse(&body).unwrap()["category"], category);
            let last = &mut notes.last_mut().unwrap()["text"];
            assert!(s(last).len() < 2000);
            *last = json!(format!("{}x", s(last)));
            assert!(input(&notes).is_none());
        }
    }

    #[test]
    fn covers_every_pair_within_the_learning_and_wire_limits() {
        for (len, text, expected) in [
            (50, "短记忆".to_owned(), Some(1)),
            (100, "短记忆".to_owned(), Some(6)),
            (15, "\\\n\"".repeat(665), None),
        ] {
            let notes: Vec<_> = (0..len)
                .map(|i| {
                    json!({"memoryId":format!("m{i}"),
                "accountKey":"owner","trust":"owner","kind":"fact","category":"knowledge",
                "chatId":"oc_work","allowedChatIds":["oc_work"],"expiresAtMs":null,"text":text})
                })
                .collect();
            let rows = index(&notes, "owner", 1);
            let mut plan = Plan::new(&notes, &rows, &[]);
            if let Some(count) = expected {
                assert_eq!(plan.count, count);
            }
            let mut compared = HashSet::new();
            for _ in 0..plan.count {
                let ids = plan.next().unwrap();
                let body = memory_organization_input("owner", &notes, &ids, 1).unwrap();
                assert!(ids.len() <= crate::LEARNING_BATCH_LIMIT);
                assert!(body.len() + MEMORY_ORGANIZATION_PROMPT.len() <= 24_000);
                for (i, left) in ids.iter().enumerate() {
                    for right in &ids[i + 1..] {
                        compared.insert((left.clone(), right.clone()));
                    }
                }
            }
            assert!(plan.next().is_none());
            assert_eq!(compared.len(), len * (len - 1) / 2);
        }
    }
}
