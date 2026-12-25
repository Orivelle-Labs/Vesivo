//! Preserve Feishu's tree order across page boundaries. The API returns a
//! flat list. In particular table cells aren't siblings of the table.
use super::*;

const SCOPES: &[&str] = &["docx:document:readonly", "docx:document"];
const OMITTED: &str = "部分嵌入内容无法读取。";

impl Reader<'_> {
    pub(super) fn docx(&mut self, id: &str) -> Result<Document> {
        let meta = self.fetch("documentMeta", json!({"documentId":id}), SCOPES)?;
        allow(
            meta["documentId"] == id && meta["title"].is_string(),
            CHANGED,
        )?;
        let mut doc = Document {
            title: s(&meta["title"]).into(),
            version: meta["revision"].clone(),
            ..Default::default()
        };
        let mut nodes = HashMap::new();
        let mut pages = HashSet::new();
        let mut cursor = V::Null;
        let mut bytes = 0;
        loop {
            let response = self.fetch(
                "cloudBlocks",
                json!({"documentId":id,"revision":doc.version,"pageToken":cursor}),
                SCOPES,
            );
            let page = match response {
                // A block representation is not available for every document.
                // The plain body is labelled as such, never presented as full fidelity.
                Err(e)
                    if pages.is_empty()
                        && matches!(e.kind.as_str(), "unsupported" | "validation") =>
                {
                    let plain = self.fetch("documentBody", json!({"documentId":id}), SCOPES)?;
                    doc.text = plain["content"]
                        .as_str()
                        .ok_or_else(|| safe_error("protocol"))?
                        .into();
                    doc.note = "仅取得纯文本，未核对图片和表格。".into();
                    return Ok(doc);
                }
                r => r?,
            };
            for block in page["items"]
                .as_array()
                .ok_or_else(|| safe_error("protocol"))?
            {
                bytes += block.to_string().len();
                if bytes > 32 * 1024 * 1024 {
                    return Err(safe_error("unsupported"));
                }
                let key = s(&block["block_id"]);
                if key.is_empty() || nodes.insert(key.to_owned(), block.clone()).is_some() {
                    return Err(safe_error("protocol"));
                }
            }
            if !yes(&page["has_more"]) {
                break;
            }
            let next = s(&page["page_token"]);
            if next.is_empty() || !pages.insert(next.to_owned()) {
                return Err(safe_error("protocol"));
            }
            cursor = json!(next);
        }
        if !nodes.contains_key(id) {
            return Err(safe_error("protocol"));
        }
        render(&mut nodes, id, &mut doc, 0)?;
        if !nodes.is_empty() {
            doc.note = OMITTED.into()
        }
        doc.text.truncate(doc.text.trim_end().len());
        if doc.version.is_null() {
            let end = self.fetch("documentMeta", json!({"documentId":id}), SCOPES)?;
            allow(end == meta, CHANGED)?;
        }
        Ok(doc)
    }
}

fn rich(value: &V, doc: &mut Document) {
    for elem in items(&value["elements"]) {
        if let Some(text) = elem["text_run"]["content"]
            .as_str()
            .or_else(|| elem["equation"]["content"].as_str())
            .or_else(|| elem["mention_doc"]["title"].as_str())
        {
            doc.text.push_str(text);
        } else if elem["mention_user"].is_object() {
            doc.text.push_str("@成员");
        } else {
            doc.note = OMITTED.into();
            doc.text.push_str("[未读取的行内内容]");
        }
    }
}
fn render(
    nodes: &mut HashMap<String, V>,
    id: &str,
    doc: &mut Document,
    depth: usize,
) -> Result<()> {
    if depth > 96 {
        return Err(safe_error("unsupported"));
    }
    let Some(node) = nodes.remove(id) else {
        doc.note = OMITTED.into();
        doc.text.push_str("[缺少内容块]\n");
        return Ok(());
    };
    let typ = n(&node["block_type"]);
    let mut children = items(&node["children"]);
    if typ == 31 {
        if !items(&node["table"]["cells"]).is_empty() {
            children = items(&node["table"]["cells"])
        }
        let cols = n(&node["table"]["property"]["column_size"]);
        if !(1..=16384).contains(&cols) {
            return Err(safe_error("protocol"));
        }
        doc.text.push_str("\n[表格]\n");
        for row in children.chunks(cols as usize) {
            for cell in row {
                doc.text.push('|');
                let start = doc.text.len();
                render(nodes, s(cell), doc, depth + 1)?;
                let value = doc.text.split_off(start);
                doc.text
                    .push_str(&value.trim().replace('|', "\\|").replace('\n', " / "));
            }
            doc.text.push_str("|\n");
        }
        return Ok(());
    }
    let heading;
    let key = match typ {
        1 => "page",
        2 => "text",
        3..=11 => {
            doc.text.push_str(&"#".repeat((typ - 2) as usize));
            doc.text.push(' ');
            heading = format!("heading{}", typ - 2);
            &heading
        }
        12 => {
            doc.text.push_str("- ");
            "bullet"
        }
        13 => {
            doc.text.push_str("1. ");
            "ordered"
        }
        14 => {
            doc.text.push_str("~~~\n");
            "code"
        }
        15 => {
            doc.text.push_str("> ");
            "quote"
        }
        17 => {
            doc.text.push_str(if yes(&node["todo"]["style"]["done"]) {
                "[x] "
            } else {
                "[ ] "
            });
            "todo"
        }
        27 => {
            let token = s(&node["image"]["token"]);
            if crate::cloud::token(token) {
                doc.media.push(token.into());
                doc.text.push_str(&format!("[图片 {}]\n", doc.media.len()));
            } else {
                doc.note = OMITTED.into();
                doc.text.push_str("[图片不可用]\n");
            }
            ""
        }
        19 | 22 | 23 | 24 | 32 | 34 => "",
        _ => {
            doc.note = OMITTED.into();
            doc.text.push_str("[未读取的嵌入内容]\n");
            ""
        }
    };
    if !key.is_empty() {
        rich(&node[key], doc);
        doc.text.push('\n');
        if typ == 14 {
            doc.text.push_str("~~~\n")
        }
    }
    for child in children {
        render(nodes, s(child), doc, depth + 1)?;
    }
    Ok(())
}
