use super::*;
use crate::agent::inference::ImageInput;
use std::collections::VecDeque;

// Only the final call can propose a reply. Intermediate notes and media
// references remain in the bound, cancellable job, never in agent_contexts.
#[derive(Default)]
pub(super) struct Batches {
    parts: VecDeque<Part>,
    notes: String,
    index: usize,
    total: usize,
    sources: Vec<V>,
    documents: usize,
    incomplete: usize,
}
struct Part {
    info: V,
    image: Option<V>,
}
fn segments(mut text: &str) -> Vec<&str> {
    let mut out = vec![];
    while !text.is_empty() {
        let mut cost = 0;
        let mut end = text.len();
        for (i, c) in text.char_indices() {
            cost += match c {
                '\n' | '\r' | '\t' => 3,
                '"' | '\\' => 4,
                '\0'..='\u{001f}' => 7,
                _ => c.len_utf8(),
            };
            if cost > 8500 {
                end = i;
                break;
            }
        }
        if end < text.len() {
            // Prefer a heading, then complete lines, then the nearest scalar.
            let prefix = &text[..end];
            if let Some(i) = prefix
                .rfind("\n#")
                .filter(|i| *i > end / 3)
                .or_else(|| prefix.rfind('\n').filter(|i| *i > end / 2))
            {
                end = i + 1;
            }
        }
        out.push(&text[..end]);
        text = &text[end..];
    }
    out
}
impl Batches {
    pub(super) fn begin(&mut self, rows: &mut Vec<V>) {
        self.documents = rows.len();
        for (index, row) in rows.iter_mut().enumerate() {
            row["documentNumber"] = json!(index + 1);
        }
        if rows.iter().all(|r| items(&r["pictures"]).is_empty())
            && rows.iter().map(|r| r.to_string().len()).sum::<usize>() <= 8500
        {
            return;
        }
        let mut remaining = 3200usize;
        for mut row in rows.drain(..) {
            let obj = row.as_object_mut().expect("internal cloud material");
            let text = obj.remove("text").unwrap_or_default();
            let pictures = obj.remove("pictures").unwrap_or_default();
            let incomplete = !row["unavailable"].is_null() || !row["note"].is_null();
            self.incomplete += usize::from(incomplete);
            // The model's notes can lose a source or omit an error. Keep a
            // separate, bounded manifest for the final comparison.
            let cost = json!(row.to_string()).to_string().len();
            if cost <= remaining {
                self.sources.push(row.clone());
                remaining -= cost;
            }
            let mut blocks = segments(s(&text));
            if blocks.is_empty() {
                blocks.push("")
            }
            for (index, chunk) in blocks.into_iter().enumerate() {
                self.parts.push_back(Part {
                    info: merged(row.clone(), &json!({"section":index+1,"text":chunk})),
                    image: None,
                });
            }
            for (i, pic) in items(&pictures).iter().enumerate() {
                if pic.is_null() {
                    continue;
                }
                self.parts.push_back(Part {
                    info: merged(row.clone(), &json!({"picture":i+1})),
                    image: Some(pic.clone()),
                });
            }
        }
        self.total = self.parts.len();
    }
    pub(super) fn next(
        &mut self,
        service: &Service,
        t: &V,
        p: &V,
        context: &V,
    ) -> Result<Option<i64>> {
        while let Some(part) = self.parts.front() {
            service.agent_base(t, Some(p), false)?;
            if service
                .agent
                .deadline
                .is_some_and(|d| d - service.now() < CLOUD_BATCH_RESERVE_MS)
            {
                return Ok(Some(service.now() + 100));
            }
            let mut data = selected(
                context,
                &[
                    "messages",
                    "incoming",
                    "context",
                    "ownerNote",
                    "instruction",
                    "latestMessageId",
                    "chatType",
                ],
            );
            extend(
                &mut data,
                json!({"documentPart":part.info,"index":self.index+1,"total":self.total,"earlierFindings":[{"findings":self.notes}]}),
            );
            let input = image_batches::with_context(
                json!([{"role":"system","content":crate::cloud::OBSERVE},{"role":"user"}]),
                data,
                &[],
            )?;
            let result = service.infer_parts(
                t,
                p,
                &input,
                None,
                ImageInput::Cloud(part.image.as_slice()),
            )?;
            check(
                result["role"] == "assistant"
                    && text(&result["content"], 32768)
                    && result
                        .get("toolCalls")
                        .is_none_or(|a| a.is_array() && items(a).is_empty()),
                "protocol",
                "云文档分析没有返回有效的阅读记录，本次未生成回复。",
            )?;
            self.notes = excerpt(s(&result["content"]), 1600);
            self.parts.pop_front();
            self.index += 1;
        }
        Ok(None)
    }
    pub(super) fn content(&self, rows: &[V]) -> V {
        if self.total == 0 {
            json!(rows)
        } else {
            json!([{"partsRead":self.index,"findings":self.notes,"documentCount":self.documents,
                "incompleteCount":self.incomplete,"sources":self.sources}])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_unicode_and_nested_json_budgets() {
        let source = "# 开头\n一行🌷\\\n\t\"数字123\"".repeat(3000);
        let parts = segments(&source);
        assert!(parts.len() > 4);
        assert_eq!(parts.concat(), source);
        for part in parts {
            assert!(json!(json!(part).to_string()).to_string().len() < 8600)
        }
    }
}
