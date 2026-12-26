//! Disposable GitHub Actions SCM account only. No network, browser, login,
//! caller-supplied application ID, file name, credential or command arguments.
use super::*;

const APP: &str = "cli_0000000000000000";

fn phase(kind: &'static str) -> impl FnOnce(Error) -> Error {
    move |_| transport_error(kind)
}

// Run inside the real service account, on the same blocking worker as a
// document download. Inputs are embedded synthetic bytes, never user files.
fn media(cancelled: &dyn Fn() -> bool) -> Result<()> {
    use crate::adapter::{
        cloud::content::{
            file,
            fixtures::{docx_fixture, pdf_fixture, pptx_fixture},
        },
        images,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use vesivo_core::vision;
    let png = include_bytes!("../../../../../src-tauri/icons/icon.png");
    let jpeg = images::jpeg(png).ok_or_else(|| transport_error("fixture_png"))?;
    if !vision::jpeg(&STANDARD.encode(jpeg)) {
        return Err(transport_error("fixture_jpeg"));
    }
    let text =
        file(&pdf_fixture(true), cancelled).ok_or_else(|| transport_error("fixture_pdf_text"))?;
    if !s(&text["text"]).contains("Synthetic 42") || text["pictures"] != json!([]) {
        return Err(transport_error("fixture_pdf_text"));
    }
    let page =
        file(&pdf_fixture(false), cancelled).ok_or_else(|| transport_error("fixture_pdf_image"))?;
    if !vision::jpeg(s(&page["pictures"][0])) || text["digest"] == page["digest"] {
        return Err(transport_error("fixture_pdf_image"));
    }
    for (bytes, expected, stage) in [
        (docx_fixture(), "正文合计", "fixture_docx"),
        (pptx_fixture(), "第二页", "fixture_pptx"),
    ] {
        let doc = file(&bytes, cancelled).ok_or_else(|| transport_error(stage))?;
        if !s(&doc["text"]).contains(expected) || doc.to_string().contains("PRIVATE") {
            return Err(transport_error(stage));
        }
    }
    Ok(())
}

pub(crate) fn acceptance(
    root: &Path,
    cli: &Path,
    action: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let profile = |op: &str| dispatch(root, cli, "profile", json!({"operation":op}), cancelled);
    let credential = |op: &str, id: Uuid| {
        dispatch(
            root,
            cli,
            "credential",
            json!({"operation":op,"attemptId":id}),
            cancelled,
        )
    };
    let check = |present: bool| -> Result<()> {
        if profile("hasConfig").map_err(phase("fixture_profile"))? != present {
            return Err(transport_error("fixture_presence"));
        }
        if present {
            let value = profile("readConfig").map_err(phase("fixture_readback"))?;
            if value["appId"] != APP || value["dpopMode"] != "required" {
                return Err(transport_error("fixture_policy"));
            }
        }
        let _guard = enter(root, cli, cancelled).map_err(phase("fixture_owner"))?;
        let mut ledger = Ledger::load(root).map_err(phase("fixture_ledger"))?;
        ledger
            .check_fixture(present.then_some(APP))
            .map_err(phase("fixture_inventory"))?;
        if directories(root).map_err(phase("fixture_directories"))? != [None] {
            return Err(transport_error("fixture_directories"));
        }
        let base = feishu_directory(root, None);
        let list = || -> Result<V> {
            let out = output(
                environment(root, cli, &base),
                &["profile", "list"],
                cancelled,
            )
            .map_err(phase("fixture_list"))?;
            let profiles: V = serde_json::from_slice(&out.stdout)
                .map_err(|_| transport_error("fixture_parse"))?;
            if present {
                if profiles.as_array().map(Vec::len) != Some(1)
                    || profiles[0]["name"] != "vesivo"
                    || profiles[0]["appId"] != APP
                {
                    return Err(transport_error("fixture_app"));
                }
                handoff::verify_app(root, cli, None, APP, cancelled)
                    .map_err(phase("fixture_status"))?;
            } else if profiles != json!([]) {
                return Err(transport_error("fixture_empty"));
            }
            Ok(V::Null)
        };
        if present {
            ledger
                .invoke(root, None, None, list)
                .map_err(|e| match e.kind.as_str() {
                    "fixture_list" | "fixture_parse" | "fixture_app" | "fixture_status" => e,
                    _ => transport_error("fixture_reconcile"),
                })?;
        } else {
            list()?;
        }
        ledger
            .check_fixture(present.then_some(APP))
            .map_err(phase("fixture_after"))
    };
    match action {
        "create" => {
            check(false)?;
            let attempt = Uuid::new_v4();
            {
                let _guard = enter(root, cli, cancelled).map_err(phase("fixture_owner"))?;
                handoff::fixture(root, attempt, APP).map_err(phase("fixture_save"))?;
            }
            let public: V = serde_json::from_str(s(
                &credential("get", attempt).map_err(phase("fixture_open"))?
            ))
            .map_err(|_| transport_error("fixture_receipt"))?;
            if public["stage"] != "created"
                || public["storedByService"] != true
                || public["appId"] != APP
                || !only(
                    &public,
                    &["stage", "storedByService", "appId", "createdAtMs"],
                )
            {
                return Err(transport_error("fixture_receipt"));
            }
            for (name, params, stage) in [
                (
                    "configInit",
                    json!({"appId":APP,"attemptId":attempt}),
                    "fixture_config",
                ),
                ("requireDpop", json!({}), "fixture_dpop"),
            ] {
                let reply = dispatch(
                    root,
                    cli,
                    "cli",
                    json!({"name":name,"params":params,"slot":null}),
                    cancelled,
                )
                .map_err(|error| {
                    if name == "requireDpop" && error.kind.starts_with("fixture_dpop_") {
                        error
                    } else {
                        transport_error(stage)
                    }
                })?;
                if reply["ok"] != true {
                    return Err(transport_error(stage));
                }
            }
            credential("delete", attempt).map_err(phase("fixture_delete"))?;
            if !credential("get", attempt)
                .map_err(phase("fixture_deleted"))?
                .is_null()
            {
                return Err(transport_error("fixture_deleted"));
            }
            check(true)
        }
        "verify" => {
            check(true)?;
            let _guard = enter(root, cli, cancelled).map_err(phase("fixture_owner"))?;
            media(cancelled)
        }
        "clear" => {
            check(true)?;
            if profile("clear").map_err(phase("fixture_clear"))? != true {
                return Err(transport_error("fixture_clear"));
            }
            Ok(())
        }
        "empty" => check(false),
        _ => Err(invalid()),
    }
}
