use super::*;

impl Reader<'_> {
    pub(super) fn file(&mut self, id: &str) -> Result<Document> {
        let data = self.fetch(
            "cloudFile",
            json!({"token":id}),
            &[
                "drive:file:download",
                "drive:file:readonly",
                "drive:file",
                "drive:drive:readonly",
                "drive:drive",
            ],
        )?;
        let digest = s(&data["digest"]);
        if digest.len() != 64 || !digest.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(safe_error("protocol"));
        }
        let pictures: Vec<_> = items(&data["pictures"])
            .iter()
            .map(|v| s(v).to_owned())
            .collect();
        if s(&data["text"]).trim().is_empty() && pictures.is_empty() {
            return Err(safe_error("unsupported"));
        }
        Ok(Document {
            title: s(&data["title"]).into(),
            text: s(&data["text"]).into(),
            note: s(&data["note"]).into(),
            version: data["digest"].clone(),
            pictures,
            ..Default::default()
        })
    }

    pub(super) fn slides(&mut self, id: &str, link: &Link) -> Result<Document> {
        let mut input = json!({"documentId":id});
        if let Some(value) = link.selectors.get("slide") {
            input["slide"] = if value.bytes().all(|v| v.is_ascii_digit()) {
                json!(
                    value
                        .parse::<u32>()
                        .ok()
                        .filter(|v| (1..=i32::MAX as u32).contains(v))
                        .ok_or_else(|| safe_error("validation"))?
                )
            } else {
                json!(value)
            };
        }
        let data = self.fetch("cloudSlides", input.clone(), &["slides:presentation:read"])?;
        let pages = items(&data["pages"]);
        if !data["revision"].is_u64()
            || pages.is_empty()
            || pages.len() > 1024
            || (input.get("slide").is_some() && pages.len() != 1)
        {
            return Err(safe_error("protocol"));
        }
        let mut doc = Document {
            title: s(&data["title"]).into(),
            version: data["revision"].clone(),
            ..Default::default()
        };
        let mut image_bytes = 0;
        let mut valid = false;
        for (i, page) in pages.iter().enumerate() {
            let index = input.get("slide").cloned().unwrap_or_else(|| json!(i + 1));
            if index != page["page"] {
                return Err(safe_error("protocol"));
            }
            let text = s(&page["text"]);
            valid |= !text.trim().is_empty();
            doc.text.push_str(&format!(
                "\n# 幻灯片 {}\n{text}\n",
                index
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| index.to_string())
            ));
            if !yes(&page["graphics"]) {
                continue;
            }
            if image_bytes >= 16 * 1024 * 1024 {
                doc.note = "部分页面超过图片预算，仅读取了文字。".into();
                doc.text.push_str("[图表未读]\n");
                continue;
            }
            let page_image = self.fetch(
                "cloudSlidePicture",
                json!({"documentId":id,"slide":index}),
                &["slides:presentation:screenshot"],
            );
            match page_image {
                Ok(image) if vision::jpeg(s(&image["jpeg"])) => {
                    // The API may omit the screenshot revision, or encode it as
                    // an integer or a decimal string. Never mix known versions.
                    let revision = &image["revision"];
                    if !revision.is_null() {
                        let number = revision.as_u64().or_else(|| {
                            revision
                                .as_str()
                                .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
                                .and_then(|v| v.parse().ok())
                        });
                        if number != data["revision"].as_u64() {
                            return Err(safe_error("protocol"));
                        }
                    }
                    valid = true;
                    let jpeg = s(&image["jpeg"]).to_string();
                    image_bytes += jpeg.len();
                    doc.pictures.push(jpeg);
                    doc.text
                        .push_str(&format!("[附图 {}]\n", doc.pictures.len()));
                }
                Err(e)
                    if matches!(
                        e.kind.as_str(),
                        "auth" | "process" | "network" | "rate_limit"
                    ) =>
                {
                    return Err(e);
                }
                _ => {
                    doc.text.push_str("[图表未读]\n");
                    doc.note = "部分页面仅有文字，请核对幻灯片截图权限。".into();
                }
            }
        }
        if !valid {
            return Err(safe_error("unsupported"));
        }
        Ok(doc)
    }
}
