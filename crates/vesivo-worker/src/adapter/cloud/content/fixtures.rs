//! Fixed inputs shared by the native tests and the offline service probe.
//! No fixture is compiled into a distribution worker.
use base64::{Engine, engine::general_purpose::STANDARD};

pub(in crate::adapter) fn pdf_fixture(text: bool) -> Vec<u8> {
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

// Each deflated fixture has a visible body and an unrelated private comment.
pub(in crate::adapter) fn docx_fixture() -> Vec<u8> {
    STANDARD.decode("UEsDBBQAAAAIAGxkmV12BxyuOwAAAFcAAAARAAAAd29yZC9kb2N1bWVudC54bWyzKbdKyU8uzU3NK7GzKbdKyk+pBNEFIKIIRJTYPVu7+Nm09qcTOl6sW2ijDxIBkUVgsgBMQnTpIxkFAFBLAwQUAAAACABsZJldewWbDhEAAAASAAAAEQAAAHdvcmQvY29tbWVudHMueG1ssym3KrELCPIMcwxxtdEHcQBQSwECFAMUAAAACABsZJlddgccrjsAAABXAAAAEQAAAAAAAAAAAAAAgAEAAAAAd29yZC9kb2N1bWVudC54bWxQSwECFAMUAAAACABsZJldewWbDhEAAAASAAAAEQAAAAAAAAAAAAAAgAFqAAAAd29yZC9jb21tZW50cy54bWxQSwUGAAAAAAIAAgB+AAAAqgAAAAAA").unwrap()
}

pub(in crate::adapter) fn pptx_fixture() -> Vec<u8> {
    STANDARD.decode("UEsDBBQAAAAIAGxkmV2Q+X+zMAAAAEMAAAAVAAAAcHB0L3NsaWRlcy9zbGlkZTIueG1ssymwKs5JsbMBUgUhRampdjaJVgUgosTu+Zo1T3b1vFy41UYfxAWRQBl9hEp9iF4AUEsDBBQAAAAIAGxkmV17BZsOEQAAABIAAAARAAAAd29yZC9jb21tZW50cy54bWyzKbcqsQsI8gxzDHG10QdxAFBLAQIUAxQAAAAIAGxkmV2Q+X+zMAAAAEMAAAAVAAAAAAAAAAAAAACAAQAAAABwcHQvc2xpZGVzL3NsaWRlMi54bWxQSwECFAMUAAAACABsZJldewWbDhEAAAASAAAAEQAAAAAAAAAAAAAAgAFjAAAAd29yZC9jb21tZW50cy54bWxQSwUGAAAAAAIAAgCCAAAAowAAAAAA").unwrap()
}
