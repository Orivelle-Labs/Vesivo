//! Read-only endpoints and response contracts for conversation documents.
//! Endpoint origins, methods, path templates and flags cannot come from a link.
use super::*;
pub(super) mod content;
fn selector(v: &V) -> Option<(&'static str, V)> {
    if uint(v).is_some_and(|n| (1..=i32::MAX as u64).contains(&n)) {
        Some(("slide_number", v.clone()))
    } else if token(s(v), 1, 128) {
        Some(("slide_id", v.clone()))
    } else {
        None
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn page_image(p: &V, d: &V) -> Option<V> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (key, value) = selector(&p["slide"])?;
    let [page] = d["slide_images"].as_array()?.as_slice() else {
        return None;
    };
    if page[key] != value || !matches!(uint(&page["format"]), Some(1 | 2)) {
        return None;
    }
    let raw = s(&page["data"]);
    let data = Zeroizing::new(STANDARD.decode(raw).ok()?);
    let bytes = images::jpeg(&data)?;
    Some(json!({"revision":d["revision"],"jpeg":STANDARD.encode(Zeroizing::new(bytes).as_slice())}))
}

pub(super) fn plan(name: &str, p: &V) -> Option<Plan> {
    let doc = s(&p["documentId"]);
    if !token(doc, 8, 128) {
        return None;
    }
    let mut query = V::Null;
    let path = match name {
        "cloudSlides" => {
            let base = format!("/open-apis/slides_ai/v1/xml_presentations/{doc}");
            if let Some(page) = p.get("slide") {
                let (key, value) = selector(page)?;
                query = json!({(key):value});
                format!("{base}/slide")
            } else {
                base
            }
        }
        "cloudSlidePicture" => {
            let (key, value) = selector(&p["slide"])?;
            let path = format!("/open-apis/slides_ai/v1/xml_presentations/{doc}/slide_images");
            // This POST lists a single existing page, never accepts XML to render.
            let mut plan = Plan::api(
                "POST",
                &path,
                V::Null,
                json!({(format!("{key}s")):[value]}),
                false,
            );
            plan.cap = 8 * 1024 * 1024;
            return Some(plan);
        }
        "cloudLegacy" => format!("/open-apis/doc/v2/{doc}/raw_content"),
        "cloudSheets" => format!("/open-apis/sheets/v3/spreadsheets/{doc}/sheets/query"),
        "cloudValues" => {
            let sheet = s(&p["sheetId"]);
            let range = s(&p["range"]);
            if !token(sheet, 1, 128)
                || !regex::Regex::new(r"^[A-Z]{1,3}[1-9][0-9]{0,6}:[A-Z]{1,3}[1-9][0-9]{0,6}$")
                    .ok()?
                    .is_match(range)
            {
                return None;
            }
            query = json!({"valueRenderOption":"FormattedValue","dateTimeRenderOption":"FormattedString"});
            format!("/open-apis/sheets/v2/spreadsheets/{doc}/values/{sheet}!{range}")
        }
        "cloudView" => {
            let tid = s(&p["tableId"]);
            let view = s(&p["viewId"]);
            if !tid.starts_with("tbl")
                || !token(tid, 4, 128)
                || !view.starts_with("vew")
                || !token(view, 4, 128)
            {
                return None;
            }
            format!("/open-apis/bitable/v1/apps/{doc}/tables/{tid}/views/{view}")
        }
        "cloudTables" | "cloudFields" | "cloudRecords" => {
            query = json!({});
            build::page(&mut query, p, 100)?;
            let tables = format!("/open-apis/bitable/v1/apps/{doc}/tables");
            if name == "cloudTables" {
                tables
            } else {
                let tid = s(&p["tableId"]);
                if !tid.starts_with("tbl") || !token(tid, 4, 128) {
                    return None;
                }
                if !p["viewId"].is_null() {
                    let view = s(&p["viewId"]);
                    if !view.starts_with("vew") || !token(view, 4, 128) {
                        return None;
                    }
                    query["view_id"] = json!(view);
                }
                let kind = if name == "cloudFields" {
                    "fields"
                } else {
                    "records"
                };
                format!("{tables}/{tid}/{kind}")
            }
        }
        _ => return None,
    };
    let mut plan = Plan::api("GET", &path, query, V::Null, false);
    plan.cap = 8 * 1024 * 1024;
    Some(plan)
}

pub(super) fn normalize(name: &str, p: &V, d: &V) -> Option<V> {
    match name {
        "cloudSlides" => content::slides(p, d),
        #[cfg(any(windows, target_os = "macos"))]
        "cloudSlidePicture" => page_image(p, d),
        "cloudLegacy" => Some(json!({"content":d["content"].as_str()?,"title":s(&d["title"])})),
        "cloudSheets" => Some(json!({"sheets":d["sheets"].as_array()?})),
        "cloudValues" => {
            let r = &d["valueRange"];
            if d["spreadsheetToken"] != p["documentId"]
                || s(&r["range"]) != format!("{}!{}", s(&p["sheetId"]), s(&p["range"]))
            {
                return None;
            }
            Some(json!({"values":r["values"].as_array()?,"revision":d["revision"]}))
        }
        "cloudView" => {
            let view = &d["view"];
            if view["view_id"] != p["viewId"] {
                return None;
            }
            let hidden = &view["property"]["hidden_fields"];
            if !hidden.is_null() && !hidden.as_array()?.iter().all(V::is_string) {
                return None;
            }
            Some(json!({"hidden":hidden}))
        }
        "cloudTables" | "cloudFields" | "cloudRecords" => {
            let more = d["has_more"].as_bool()?;
            if more && s(&d["page_token"]).is_empty() {
                return None;
            }
            let rows = if d["items"].is_null() && !more && d["total"] == 0 {
                vec![]
            } else {
                d["items"].as_array()?.clone()
            };
            Some(json!({"items":rows,"has_more":more,"page_token":d["page_token"]}))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_read_routes_are_bounded_and_view_specific() {
        let mut args = json!({"documentId":"DocFixture01","tableId":"tblAll","viewId":"vewSubset","pageToken":"next-page"});
        let read = plan("cloudRecords", &args).unwrap();
        assert!(!read.write);
        assert_eq!(
            &read.args[..5],
            [
                "api",
                "GET",
                "/open-apis/bitable/v1/apps/DocFixture01/tables/tblAll/records",
                "--as",
                "user"
            ]
        );
        let params: V = serde_json::from_str(read.args.last().unwrap()).unwrap();
        assert_eq!(params["view_id"], "vewSubset");
        assert_eq!(params["page_token"], "next-page");
        args["tableId"] = json!("tblX/../../evil");
        assert!(plan("cloudRecords", &args).is_none());
        let mut p = json!({"documentId":"DocFixture01","sheetId":"Sh01","range":"C3:E4"});
        assert!(plan("cloudValues", &p).is_some());
        assert!(normalize("cloudValues",&p,&json!({"spreadsheetToken":"DocFixture01","valueRange":{"range":"Other!C3:E4","values":[]}})).is_none());
        p["range"] = json!("B3:E4?range=all");
        assert!(plan("cloudValues", &p).is_none());
    }
}
