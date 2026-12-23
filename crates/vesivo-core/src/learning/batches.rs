use super::*;

// The model budget includes the system prompt, tools and JSON encoding of
// the user message. Reserve space for them and for existing memory hints.
pub const LEARNING_BATCH_LIMIT: usize = 50;
pub(super) const SAMPLE_BYTES: usize = 18_500;

pub(super) fn batches(rows: &[V]) -> Vec<&[V]> {
    let sizes: Vec<_> = rows
        .iter()
        .map(|row| {
            // Include a worst-case two-digit batch index. The array itself
            // is encoded as a string inside the model request.
            let mut sample = row["sample"].clone();
            sample["index"] = json!(LEARNING_BATCH_LIMIT - 1);
            json!(sample.to_string()).to_string().len() - 2 + 1
        })
        .collect();
    let mut chunks = vec![];
    let (mut start, mut used) = (0, 0);
    for (i, &size) in sizes.iter().enumerate() {
        if i > start && (i - start == LEARNING_BATCH_LIMIT || used + size > SAMPLE_BYTES) {
            chunks.push(&rows[start..i]);
            start = i;
            used = 0;
        }
        used += size;
    }
    // Avoid a tiny last call (e.g. 51 short messages become 26 + 25).
    if let Some(previous) = chunks.last_mut() {
        let from = start - previous.len();
        while start - from > rows.len() - start + 1 && used + sizes[start - 1] <= SAMPLE_BYTES {
            start -= 1;
            used += sizes[start];
        }
        *previous = &rows[from..start];
    }
    if start < rows.len() {
        chunks.push(&rows[start..]);
    }
    chunks
}

pub fn plan_binding(plan: &[V]) -> Option<String> {
    match plan {
        [] => None,
        [one] => one["binding"].as_str().map(str::to_owned),
        _ => Some(digest(&json!(
            plan.iter().map(|b| &b["binding"]).collect::<Vec<_>>()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_by_encoded_bytes_and_balance_small_tail_without_reordering() {
        let short = vec![json!({"sample":{"actual":"你好"}}); 101];
        let lengths = |rows: &[V]| batches(rows).iter().map(|v| v.len()).collect::<Vec<_>>();
        assert_eq!(lengths(&short[..50]), [50]);
        assert_eq!(lengths(&short[..51]), [26, 25]);
        assert_eq!(lengths(&short), [50, 26, 25]);
        let long: Vec<_> = (0..39)
            .map(|i| json!({"sample":{"actual":"中\"".repeat(190),"index":i}}))
            .collect();
        let chunks = batches(&long);
        assert!(chunks.len() > 1);
        for part in &chunks {
            let samples = json!(part.iter().map(|v| &v["sample"]).collect::<Vec<_>>());
            assert!(json!(samples.to_string()).to_string().len() <= SAMPLE_BYTES + 3);
        }
        assert_eq!(chunks.concat(), long);
    }
}
