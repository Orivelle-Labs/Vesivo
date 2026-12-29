use super::*;

pub const LEARNING_BATCH_LIMIT: usize = 50;

pub(super) fn batches(rows: &[V], read_limit: usize) -> Vec<&[V]> {
    // A single reply and its evidence must stay together. If even a fresh
    // read window cannot cover it, leave it queued without blocking its peers.
    rows.split(|row| n(&row["sample"]["imageCount"]) as usize > read_limit)
        .flat_map(|run| contiguous_batches(run, read_limit))
        .collect()
}

fn contiguous_batches(rows: &[V], read_limit: usize) -> Vec<&[V]> {
    // Keep one model call per receipt. Reserve room for the largest
    // possible encoded pictures and do not count repeated citations twice.
    let max_picture = vision::MAX_ENCODED + vision::image_cost("", "") + 160; // longest stable ID
    let image_limit = read_limit.min(vision::IMAGE_BUDGET / max_picture);
    let fits_images = |part: &[V]| {
        let mut seen = HashSet::new();
        part.iter()
            .flat_map(|row| items(&row["imageRefs"]))
            .filter(|r| seen.insert(s(&r["id"])))
            .map(|r| n(&r["count"]) as usize)
            .sum::<usize>()
            <= image_limit
    };
    let sizes: Vec<_> = rows
        .iter()
        .map(|row| {
            // Include a worst-case two-digit batch index. The array itself
            // is encoded as a string inside the model request.
            let mut sample = row["sample"].clone();
            sample["index"] = json!(LEARNING_BATCH_LIMIT - 1);
            let count = n(&sample["imageCount"]) as usize;
            if count > 0 {
                sample["imageIndices"] = json!(vec![read_limit; count]);
            }
            // Multiple sources also get a per-segment label. A separate
            // escaped ,"incomingImageIndices":[100] per picture bounds it.
            let labels = if items(&row["imageRefs"]).len() > 1 {
                count * 32
            } else {
                0
            };
            json!(sample.to_string()).to_string().len() - 2 + 1 + labels
        })
        .collect();
    let mut chunks = vec![];
    let (mut start, mut used) = (0, 0);
    for (i, &size) in sizes.iter().enumerate() {
        if i > start
            && (i - start == LEARNING_BATCH_LIMIT
                || used + size > SAMPLE_BYTES
                || !rows[i]["imageRefs"].is_null() && !fits_images(&rows[start..=i]))
        {
            chunks.push(&rows[start..i]);
            start = i;
            used = 0;
        }
        used += size;
    }
    // Avoid a tiny last call (e.g. 51 short messages become 26 + 25).
    if let Some(previous) = chunks.last_mut() {
        let from = start - previous.len();
        while start - from > rows.len() - start + 1
            && used + sizes[start - 1] <= SAMPLE_BYTES
            && fits_images(&rows[start - 1..])
        {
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
        let lengths = |rows: &[V]| batches(rows, 4).iter().map(|v| v.len()).collect::<Vec<_>>();
        assert_eq!(lengths(&short[..50]), [50]);
        assert_eq!(lengths(&short[..51]), [26, 25]);
        assert_eq!(lengths(&short), [50, 26, 25]);
        let long: Vec<_> = (0..39)
            .map(|i| json!({"sample":{"actual":"中\"".repeat(190),"index":i}}))
            .collect();
        let chunks = batches(&long, 4);
        assert!(chunks.len() > 1);
        for part in &chunks {
            let samples = json!(part.iter().map(|v| &v["sample"]).collect::<Vec<_>>());
            assert!(json!(samples.to_string()).to_string().len() <= SAMPLE_BYTES + 3);
        }
        assert_eq!(chunks.concat(), long);
    }
    #[test]
    fn learning_images_respect_each_grants_read_budget_and_shared_screenshots() {
        let rows = ["om_a", "om_a", "om_b", "om_c", "om_d", "om_e"].map(|id| {
            json!({"imageRefs":[{"id":id,"count":1}],"sample":{"actual":"答复","imageCount":1}})
        });
        for limit in [1, 2, 4, 100] {
            let chunks = batches(&rows, limit);
            assert_eq!(chunks.concat(), rows);
            assert_eq!(chunks[0][0], chunks[0][1]);
            for part in chunks {
                let distinct: HashSet<_> = part
                    .iter()
                    .map(|row| s(&row["imageRefs"][0]["id"]))
                    .collect();
                assert!(distinct.len() <= limit.min(4));
            }
        }
    }
}
