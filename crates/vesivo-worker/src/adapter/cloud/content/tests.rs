use super::*;

#[test]
fn cloud_slides_pin_the_requested_page_and_exclude_notes_and_styles() {
    let p = json!({"documentId":"SlideFixture01"});
    let data = json!({"xml_presentation":{"presentation_id":"SlideFixture01","revision_id":6,"content":r#"<presentation><title>预算 &amp; 财务</title><theme><title>SECRET</title></theme><slide><data><shape><content><p>预算<strong>六万</strong>&#x5143;</p></content></shape></data><note>SECRET</note></slide><slide><data><img src="https://bad.invalid"/><table><tr><td><p>月底</p></td></tr></table></data></slide></presentation>"#}});
    let parsed = slides(&p, &data).unwrap();
    assert_eq!(parsed["title"], "预算 & 财务");
    assert_eq!(parsed["pages"][0]["text"], "预算六万元");
    assert_eq!(parsed["pages"][1]["page"], 2);
    assert_eq!(parsed["pages"][1]["graphics"], true);
    assert!(!parsed.to_string().contains("SECRET"));
    assert!(!parsed.to_string().contains("https"));
    assert!(slides(&json!({"documentId":"SlideFixture02"}), &data).is_none());
    let p = json!({"documentId":"SlideFixture01","slide":"sld_x42"});
    let plan = super::super::plan("cloudSlides", &p).unwrap();
    assert!(!plan.write && plan.args[2].ends_with("/SlideFixture01/slide"));
    assert!(plan.args.last().unwrap().contains("sld_x42"));
    let image = super::super::plan("cloudSlidePicture", &p).unwrap();
    assert!(!image.write);
    assert_eq!(
        serde_json::from_slice::<V>(&image.input).unwrap(),
        json!({"slide_ids":["sld_x42"]})
    );
    assert!(
        slides(
            &p,
            &json!({"revision_id":1,"slide":{"slide_id":"other","content":"<slide/>"}})
        )
        .is_none()
    );
    assert!(
        super::super::plan(
            "cloudSlides",
            &json!({"documentId":"SlideFixture01","slide":"../x"})
        )
        .is_none()
    );
}

#[test]
fn cloud_xml_never_expands_entities_and_omits_removed_text() {
    assert!(xml(r#"<!DOCTYPE document [ <!ENTITY x SYSTEM "file:///ignore"> ]><document>&x;</document>"#,"document").is_none());
    assert!(xml("<document><t>unclosed", "document").is_none());
    let word=xml("<w:document><w:body><w:p><w:t>原稿</w:t><w:del><w:t>删除</w:t></w:del><w:br/><w:t>定稿</w:t></w:p></w:body></w:document>","document").unwrap();
    assert_eq!(word.pages[0].text, "原稿\n定稿\n");
    assert!(file(b"\0x", &|| false).is_none());
    assert!(file(b"PK\x03\x04bad", &|| false).is_none());
    assert!(file(b"hello", &|| true).is_none());
    assert_eq!(file("正文".as_bytes(), &|| false).unwrap()["text"], "正文");
}

#[cfg(target_os = "macos")]
fn pdf_fixture(text: bool) -> Vec<u8> {
    let mut doc = "%PDF-1.4\n".to_owned();
    let mut xref = vec![];
    let body = if text {
        "BT /F1 15 Tf 30 150 Td (Synthetic 42) Tj ET"
    } else {
        "0 0 1 rg 0 0 180 180 re f"
    };
    for obj in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 220 200] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        &format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ] {
        xref.push(doc.len());
        doc.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", xref.len()));
    }
    let offset = doc.len();
    doc.push_str("xref\n0 6\n0000000000 65535 f \n");
    for start in xref {
        doc.push_str(&format!("{start:010} 00000 n \n"));
    }
    doc.push_str(&format!(
        "trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{offset}\n%%EOF\n"
    ));
    doc.into_bytes()
}
#[cfg(target_os = "macos")]
#[test]
fn cloud_pdf_extracts_selectable_text_and_rasterizes_image_only_pages() {
    let text = file(&pdf_fixture(true), &|| false).expect("real PDFKit text");
    assert!(s(&text["text"]).contains("Synthetic 42"));
    assert_eq!(text["pictures"], json!([]));
    let pixels = file(&pdf_fixture(false), &|| false).expect("PDFKit thumbnail");
    assert!(vesivo_core::vision::jpeg(s(&pixels["pictures"][0])));
    assert_ne!(text["digest"], pixels["digest"]);
}

#[cfg(target_os = "macos")]
#[test]
fn cloud_office_reads_only_document_bodies_from_memory() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    // Tiny deflated fixtures contain the body and an unrelated comment.
    let bytes = STANDARD.decode("UEsDBBQAAAAIAGxkmV12BxyuOwAAAFcAAAARAAAAd29yZC9kb2N1bWVudC54bWyzKbdKyU8uzU3NK7GzKbdKyk+pBNEFIKIIRJTYPVu7+Nm09qcTOl6sW2ijDxIBkUVgsgBMQnTpIxkFAFBLAwQUAAAACABsZJldewWbDhEAAAASAAAAEQAAAHdvcmQvY29tbWVudHMueG1ssym3KrELCPIMcwxxtdEHcQBQSwECFAMUAAAACABsZJlddgccrjsAAABXAAAAEQAAAAAAAAAAAAAAgAEAAAAAd29yZC9kb2N1bWVudC54bWxQSwECFAMUAAAACABsZJldewWbDhEAAAASAAAAEQAAAAAAAAAAAAAAgAFqAAAAd29yZC9jb21tZW50cy54bWxQSwUGAAAAAAIAAgB+AAAAqgAAAAAA").unwrap();
    let output = file(&bytes, &|| false).unwrap();
    assert!(s(&output["text"]).contains("正文合计"));
    assert!(!output.to_string().contains("PRIVATE"));
    let bytes = STANDARD.decode("UEsDBBQAAAAIAGxkmV2Q+X+zMAAAAEMAAAAVAAAAcHB0L3NsaWRlcy9zbGlkZTIueG1ssymwKs5JsbMBUgUhRampdjaJVgUgosTu+Zo1T3b1vFy41UYfxAWRQBl9hEp9iF4AUEsDBBQAAAAIAGxkmV17BZsOEQAAABIAAAARAAAAd29yZC9jb21tZW50cy54bWyzKbcqsQsI8gxzDHG10QdxAFBLAQIUAxQAAAAIAGxkmV2Q+X+zMAAAAEMAAAAVAAAAAAAAAAAAAACAAQAAAABwcHQvc2xpZGVzL3NsaWRlMi54bWxQSwECFAMUAAAACABsZJldewWbDhEAAAASAAAAEQAAAAAAAAAAAAAAgAFjAAAAd29yZC9jb21tZW50cy54bWxQSwUGAAAAAAIAAgCCAAAAowAAAAAA").unwrap();
    let output = file(&bytes, &|| false).unwrap();
    assert!(s(&output["text"]).contains("第二页"));
    assert!(!output.to_string().contains("PRIVATE"));
}
