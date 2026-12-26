//! Windows SCM account boundary. This module is never used by a desktop
//! process, and never accepts a directory, CLI argument list or secret.
use super::*;
use ledger::Ledger;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Mutex, MutexGuard, TryLockError},
};
use uuid::Uuid;
use vesivo_core::{feishu_directory, feishu_profile_operation, platform};

#[cfg(feature = "windows-acceptance")]
mod acceptance;
mod handoff;
mod ledger;
mod native;
#[cfg(any(feature = "windows-acceptance", test))]
mod policy_diagnostics;
mod vault;
#[cfg(feature = "windows-acceptance")]
pub(crate) use acceptance::acceptance;
#[cfg(feature = "windows-acceptance")]
pub(super) use policy_diagnostics::diagnose;
#[cfg(test)]
mod tests;

fn storage() -> Error {
    transport_error("storage")
}
fn invalid() -> Error {
    transport_error("validation")
}

fn canonical(value: &str) -> Result<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .filter(|v| !v.is_nil() && v.to_string() == value)
        .ok_or_else(invalid)
}

fn selected(p: &V) -> Result<Option<Uuid>> {
    if p["slot"].is_null() {
        Ok(None)
    } else {
        canonical(s(&p["slot"])).map(Some)
    }
}

fn valid_app(app: &str) -> bool {
    app.strip_prefix("cli_").is_some_and(|suffix| {
        (1..=120).contains(&suffix.len()) && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
    })
}

fn only(p: &V, fields: &[&str]) -> bool {
    p.as_object()
        .is_some_and(|obj| obj.keys().all(|k| fields.contains(&k.as_str())))
}

fn check_cancel(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        Err(transport_error("process"))
    } else {
        Ok(())
    }
}

fn owner_dir(root: &Path) -> PathBuf {
    root.join("external/v1/feishu-owner")
}

/// The SCM supervisor creates and ACLs the account root. Do not re-ACL an
/// existing untrusted entry or open a CLI/key store during service startup.
pub(crate) fn prepare(root: &Path) -> Result<()> {
    platform::check_private_dir(root)?;
    let base = feishu_directory(root, None);
    for dir in [
        root.join("external"),
        root.join("external/v1"),
        base.clone(),
        owner_dir(root),
    ] {
        platform::create_private_dir_all(dir)?;
    }
    for dir in [
        "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
    ] {
        platform::create_private_dir_all(base.join(dir))?;
    }
    Ok(())
}

fn enter(root: &Path, cli: &Path, cancelled: &dyn Fn() -> bool) -> Result<MutexGuard<'static, ()>> {
    // Only the verified SCM entry point binds SERVICE_PROFILE. Avoid touching
    // user registry/DPAPI/CNG even if called accidentally by the desktop.
    if !SERVICE_PROFILE
        .get()
        .is_some_and(|(data, exe)| data == root && exe == cli)
        || !platform::current_sid()?.starts_with("S-1-5-80-")
    {
        return Err(transport_error("permission"));
    }
    static OWNER: Mutex<()> = Mutex::new(());
    let guard = loop {
        check_cancel(cancelled)?;
        match OWNER.try_lock() {
            Ok(lock) => break lock,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            Err(TryLockError::Poisoned(_)) => return Err(storage()),
        }
    };
    platform::check_private_dir(root)?;
    platform::check_private_dir(owner_dir(root))?;
    if !owned_runtime(root, cli) {
        prepare(root)?;
        if !owned_runtime(root, cli) {
            return Err(storage());
        }
    }
    Ok(guard)
}

fn directories(root: &Path) -> Result<Vec<Option<Uuid>>> {
    let base = feishu_directory(root, None);
    let mut result = vec![None];
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let file = entry.file_name();
        let name = file.to_str().ok_or_else(storage)?;
        if let Some(id) = name.strip_prefix("app-") {
            let slot = canonical(id)?;
            if !private_profile(&entry.path()) {
                return Err(storage());
            }
            result.push(Some(slot));
        } else if ![
            "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
        ]
        .contains(&name)
        {
            return Err(storage());
        }
    }
    Ok(result)
}

fn configured_app(root: &Path, slot: Option<Uuid>) -> Result<Option<String>> {
    let request = |op: &str| {
        feishu_profile_operation(root, &json!({"operation":op,"slot":slot}), |_| {
            Err(storage())
        })
    };
    if request("hasConfig")? == false {
        return Ok(None);
    }
    let data = request("readConfig")?;
    if !data["proof"].is_string() || !valid_app(s(&data["appId"])) {
        return Err(storage());
    }
    Ok(Some(s(&data["appId"]).to_owned()))
}

fn output(cmd: Command, args: &[&str], cancelled: &dyn Fn() -> bool) -> Result<Output> {
    let mut plan = Plan::simple(args);
    plan.cap = 256 * 1024;
    let out = run(cmd, &plan, cancelled).map_err(|_| storage())?;
    check_cancel(cancelled)?;
    if out.exit != Some(0) {
        return Err(storage());
    }
    Ok(out)
}

fn remove_config(
    root: &Path,
    cli: &Path,
    slot: Option<Uuid>,
    app: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let base = feishu_directory(root, slot);
    // v1.0.100 writes an empty Apps list before best-effort deletion. A
    // temporary configuration keeps the actual profile intact for retries.
    let scratch = base.join("tmp").join(format!("reset-{}", Uuid::new_v4()));
    platform::create_private_dir(&scratch)?;
    let path = scratch.join("config.json");
    let staged = json!({"currentApp":"vesivo","apps":[{"name":"vesivo","appId":app,
        "brand":"feishu","users":[],"appSecret":{"source":"keychain","id":format!("appsecret:{app}")}}]});
    let mut file = platform::create_private_file(&path)?;
    file.write_all(&serde_json::to_vec(&staged)?)?;
    file.sync_all()?;
    drop(file);
    let exec = |args: &[&str]| {
        let mut cmd = environment(root, cli, &base);
        cmd.env("LARKSUITE_CLI_CONFIG_DIR", &scratch)
            .env("XDG_CONFIG_HOME", &scratch);
        output(cmd, args, cancelled)
    };
    let list = || -> Result<V> { Ok(serde_json::from_slice(&exec(&["profile", "list"])?.stdout)?) };
    let before = list()?;
    if before.as_array().map(Vec::len) != Some(1)
        || before[0]["name"] != "vesivo"
        || before[0]["appId"] != app
    {
        return Err(storage());
    }
    exec(&["config", "remove"])?;
    let mut bytes = Vec::new();
    platform::open_private_file(&path)?
        .take(64)
        .read_to_end(&mut bytes)?;
    if bytes != b"{\n  \"apps\": []\n}\n" {
        return Err(storage());
    }
    fs::remove_file(&path)?;
    if list()? != json!([]) {
        return Err(storage());
    }
    fs::remove_dir_all(&scratch)?;
    Ok(())
}

pub(crate) fn call(
    root: &Path,
    cli: &Path,
    request: &V,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    let _guard = enter(root, cli, cancelled)?;
    if !only(request, &["operation", "slot"]) {
        return Err(invalid());
    }
    let mut ledger = Ledger::load(root)?;
    let op = s(&request["operation"]);
    let resumed = ledger.resume(root, cli, cancelled)?;
    if op == "discardSlot" && resumed.is_some() && selected(request)? == resumed {
        return Ok(V::Bool(true));
    }
    if op == "commitSlot" {
        ledger.commit(root, selected(request)?.ok_or_else(invalid)?)?;
        return Ok(V::Bool(true));
    }
    let value = feishu_profile_operation(root, request, |slot| {
        ledger.cleanup(root, cli, slot, cancelled)
    })?;
    match op {
        "createSlot" => ledger.create(root, selected(request)?.ok_or_else(invalid)?)?,
        "discardSlot" | "clear" | "reset" => ledger.finish_cleanup(root)?,
        _ => (),
    }
    Ok(value)
}

pub(crate) fn dispatch(
    root: &Path,
    cli: &Path,
    kind: &str,
    params: V,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    if kind == "profile" {
        return call(root, cli, &params, cancelled);
    }
    let _guard = enter(root, cli, cancelled)?;
    let mut ledger = Ledger::load(root)?;
    ledger.resume(root, cli, cancelled)?;
    let slot = selected(&params)?;
    if !private_profile(&feishu_directory(root, slot)) {
        return Err(storage());
    }
    match kind {
        "cli" => handoff::cli(root, cli, &mut ledger, params, slot, cancelled),
        "registration" => handoff::register(root, cli, &params, slot, cancelled),
        "credential" => handoff::credential(root, &ledger, &params, slot),
        _ => Err(invalid()),
    }
}
