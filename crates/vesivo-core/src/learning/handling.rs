//! Treat a preference for handling something in person as a suggestion only.
//! Its evidence must come from distinct, already authorized owner replies.
use super::*;

pub(crate) fn project_handling(note: &V, out: &mut V) {
    if note["category"] == "preference"
        && note["trust"] == "owner"
        && !yes(&note["pending"])
        && !yes(&note["disabled"])
        && yes(&note["source"]["personalHandling"])
        && out["text"] == note["text"]
    {
        out["personalHandling"] = json!(true);
    }
}

// Preserve the order the model used when pairing evidence to indices. The
// original selection and the learning queue both validate attribution again
// after inference. No quotes, IDs, or hashes are added to the model input.
pub(super) fn supported(note: &V, rows: &[V], selected: bool) -> bool {
    let proof = items(&note["handlingProof"]);
    let indices = items(&note["indices"]);
    if proof.len() < 2 || proof.len() != indices.len() {
        return false;
    }
    let mut seen = HashSet::new();
    let mut requests = HashSet::new();
    for (index, quote) in indices.iter().zip(proof) {
        let Some(row) = index
            .as_u64()
            .and_then(|i| rows.get(i as usize))
            .filter(|_| seen.insert(index))
        else {
            return false;
        };
        let text = if selected {
            // The owner chose these messages individually. A single reply
            // review (actual/draft) has no owner-attributed selection rows.
            if row["speaker"] != "本人" {
                return false;
            }
            s(&row["text"])
        } else {
            // An edited send or a task outcome isn't a direct owner reply.
            // The first of the two anchors binds the original request.
            let anchors = items(&row["anchors"]);
            if row["source"] != "manual"
                || !row["sample"]["incoming"].is_string()
                || anchors.len() != 2
                || !requests.insert(&anchors[0])
            {
                return false;
            }
            s(&row["sample"]["actual"])
        };
        let quote = s(quote).trim();
        if quote.contains('…')
            || knowledge::empty_action(quote)
            || quote.replace("[图片]", "").trim().is_empty()
            || !(text.trim() == quote
                || text
                    .split_inclusive(['。', '！', '？', '!', '?', '\n', '；', ';'])
                    .any(|part| part.trim() == quote))
        {
            return false;
        }
    }
    true
}
