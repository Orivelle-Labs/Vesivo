use super::*;

const SHEET: &[&str] = &[
    "sheets:spreadsheet:readonly",
    "sheets:spreadsheet",
    "drive:drive:readonly",
];
const BASE: &[&str] = &["bitable:app:readonly", "bitable:app"];
const MAX: usize = 8 * 1024 * 1024;
fn column(mut i: usize) -> String {
    let mut name = String::new();
    while i != 0 {
        i -= 1;
        name.insert(0, (b'A' + (i % 26) as u8) as char);
        i /= 26;
    }
    name
}
fn address(v: &str) -> Option<(usize, usize)> {
    let a = v.replace('$', "").to_ascii_uppercase();
    let (col, row) = a.split_at(a.find(|c: char| c.is_ascii_digit())?);
    if !(1..=3).contains(&col.len()) || !col.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let x = col
        .bytes()
        .fold(0usize, |i, b| i * 26 + (b - b'A' + 1) as usize);
    let y = row.parse::<usize>().ok()?;
    ((1..=16384).contains(&x) && (1..=1_048_576).contains(&y)).then_some((x, y))
}
fn range(a: &str) -> Option<(usize, usize, usize, usize)> {
    let (from, to) = a.split_once(':').unwrap_or((a, a));
    let (x, y) = address(from)?;
    let (xx, yy) = address(to)?;
    (x <= xx && y <= yy).then_some((x, y, xx, yy))
}
// Avoid sending user identifiers, downloadable URLs, link tokens, and file
// metadata when a cell contains a rich value rather than a scalar.
fn display(v: &V, depth: usize) -> String {
    if depth > 5 {
        return "[嵌套内容]".into();
    }
    match v {
        V::Null => String::new(),
        V::String(s) => s.clone(),
        V::Array(a) => a
            .iter()
            .map(|x| display(x, depth + 1))
            .collect::<Vec<_>>()
            .join(" "),
        V::Object(o) => [
            "text",
            "name",
            "value",
            "display_value",
            "full_address",
            "link_text",
            "record_ids_text",
        ]
        .iter()
        .find_map(|key| o.get(*key))
        .map(|v| display(v, depth + 1))
        .unwrap_or_else(|| "[非文本单元格]".into()),
        _ => v.to_string(),
    }
}
fn append(doc: &mut Document, line: &str) -> Result<()> {
    if line.len() + doc.text.len() > MAX {
        return Err(safe_error("unsupported"));
    }
    doc.text.push_str(line);
    doc.text.push('\n');
    Ok(())
}
fn cell(v: &V, doc: &mut Document) -> String {
    let value = display(v, 0);
    if value.contains("[非文本单元格]") || value.contains("[嵌套内容]") {
        doc.note = "部分单元格仅显示文本。".into();
    }
    value.replace('|', "\\|").replace('\n', " / ")
}
impl Reader<'_> {
    pub(super) fn sheets(&mut self, id: &str, link: &Link) -> Result<Document> {
        let sheet = link.selectors.get("sheet");
        let requested = link.selectors.get("range");
        if sheet.is_none() && requested.is_some() {
            return Err(safe_error("validation"));
        }
        let list = self.fetch("cloudSheets", json!({"documentId":id}), SHEET)?;
        let mut doc = Document::default();
        let mut found = false;
        for tab in items(&list["sheets"]) {
            let tid = s(&tab["sheet_id"]);
            if sheet.is_some_and(|sel| sel != tid) {
                continue;
            }
            if yes(&tab["hidden"]) {
                doc.note = "隐藏工作表未读取。".into();
                continue;
            }
            if !matches!(s(&tab["resource_type"]), "sheet" | "") {
                doc.note = "部分工作表类型不支持。".into();
                continue;
            }
            let rows = tab["grid_properties"]["row_count"]
                .as_u64()
                .unwrap_or_default() as usize;
            let cols = tab["grid_properties"]["column_count"]
                .as_u64()
                .unwrap_or_default() as usize;
            if tid.is_empty() || !(1..=1_048_576).contains(&rows) || !(1..=16384).contains(&cols) {
                return Err(safe_error("protocol"));
            }
            let (x, y, end_x, end_y) = if let Some(a) = requested {
                range(a).ok_or_else(|| safe_error("validation"))?
            } else {
                (1, 1, cols, rows)
            };
            if end_x > cols || end_y > rows {
                return Err(safe_error("validation"));
            }
            found = true;
            let name = s(&tab["title"]);
            if doc.title.is_empty() {
                doc.title = if sheet.is_some() {
                    name.into()
                } else {
                    "飞书电子表格".into()
                };
            }
            append(&mut doc, &format!("# 工作表 {name}"))?;
            for col in (x..=end_x).step_by(100) {
                let right = end_x.min(col + 99);
                for row in (y..=end_y).step_by(500) {
                    let bottom = end_y.min(row + 499);
                    let a1 = format!("{}{}:{}{}", column(col), row, column(right), bottom);
                    let out = self.fetch(
                        "cloudValues",
                        json!({"documentId":id,"sheetId":tid,"range":a1}),
                        SHEET,
                    )?;
                    if !out["revision"].is_null() {
                        if !doc.version.is_null() {
                            allow(doc.version == out["revision"], CHANGED)?;
                        }
                        doc.version = out["revision"].clone();
                    }
                    let values = out["values"]
                        .as_array()
                        .ok_or_else(|| safe_error("protocol"))?;
                    if values.len() > bottom - row + 1 {
                        return Err(safe_error("protocol"));
                    }
                    append(&mut doc, &format!("[{a1}]"))?;
                    for (n, line) in values.iter().enumerate() {
                        let cells = line.as_array().ok_or_else(|| safe_error("protocol"))?;
                        if cells.len() > right - col + 1 {
                            return Err(safe_error("protocol"));
                        }
                        if cells.iter().all(|v| v.is_null() || v == "") {
                            continue;
                        }
                        let fields = cells
                            .iter()
                            .map(|v| cell(v, &mut doc))
                            .collect::<Vec<_>>()
                            .join("|");
                        append(&mut doc, &format!("{} |{fields}|", row + n))?;
                    }
                }
            }
        }
        if !found {
            return Err(safe_error("unsupported"));
        }
        Ok(doc)
    }

    fn base_pages(
        &mut self,
        action: &str,
        mut args: V,
        mut visit: impl FnMut(&V) -> Result<()>,
    ) -> Result<()> {
        let mut pages = HashSet::new();
        loop {
            let page = self.fetch(action, args.clone(), BASE)?;
            for item in items(&page["items"]) {
                visit(item)?;
            }
            if !yes(&page["has_more"]) {
                return Ok(());
            }
            let next = s(&page["page_token"]);
            if next.is_empty() || !pages.insert(next.to_owned()) {
                return Err(safe_error("protocol"));
            }
            args["pageToken"] = json!(next);
        }
    }
    pub(super) fn base(&mut self, id: &str, link: &Link) -> Result<Document> {
        let selected = link.selectors.get("table");
        let view = link.selectors.get("view");
        if selected.is_none() && view.is_some() {
            return Err(safe_error("validation"));
        }
        let mut tables = Vec::new();
        self.base_pages("cloudTables", json!({"documentId":id}), |item| {
            if selected.is_none_or(|tid| item["table_id"] == *tid) {
                tables.push((
                    s(&item["table_id"]).to_owned(),
                    s(&item["name"]).to_owned(),
                    item["revision"].clone(),
                ));
            }
            Ok(())
        })?;
        if tables.is_empty() {
            return Err(safe_error("not_found"));
        }
        let mut doc = Document {
            title: "飞书多维表格".into(),
            version: json!([]),
            ..Default::default()
        };
        for (tid, title, rev) in tables {
            if tid.is_empty() {
                return Err(safe_error("protocol"));
            }
            if selected.is_some() {
                doc.title = title.clone()
            }
            push(&mut doc.version, json!([tid, rev]))?;
            append(&mut doc, &format!("# 数据表 {title}"))?;
            let params = json!({"documentId":id,"tableId":tid,"viewId":view});
            let hidden = if view.is_some() {
                self.fetch("cloudView", params.clone(), BASE)?["hidden"].clone()
            } else {
                V::Null
            };
            let mut fields = Vec::new();
            self.base_pages("cloudFields", params.clone(), |field| {
                if !items(&hidden).is_empty() && !field["field_id"].is_string() {
                    return Err(safe_error("protocol"));
                }
                if !has(&hidden, &field["field_id"])
                    && !yes(&field["is_hidden"])
                    && !yes(&field["hidden"])
                    && !s(&field["field_name"]).is_empty()
                {
                    fields.push(s(&field["field_name"]).to_owned());
                }
                Ok(())
            })?;
            if fields.is_empty() {
                return Err(safe_error("unsupported"));
            }
            append(&mut doc, &format!("|{}|", fields.join("|")))?;
            self.base_pages("cloudRecords", params, |record| {
                if !record["fields"].is_object() {
                    return Err(safe_error("protocol"));
                }
                let line = fields
                    .iter()
                    .map(|f| cell(&record["fields"][f], &mut doc))
                    .collect::<Vec<_>>()
                    .join("|");
                append(&mut doc, &format!("|{line}|"))
            })?;
        }
        Ok(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_a1_preserves_shared_range() {
        assert_eq!(range("$B$10:AA92"), Some((2, 10, 27, 92)));
        assert_eq!(column(703), "AAA");
        for bad in [
            "A0",
            "B10:A2",
            "A2:",
            "A0:AZ10000000000",
            "sheet!B3",
            "T1?other",
        ] {
            assert_eq!(range(bad), None)
        }
    }
}
