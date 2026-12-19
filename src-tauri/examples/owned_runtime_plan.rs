//! Build-only plan for the two fixed signed-runtime smoke checks. Reuse the
//! production OS policy; this helper never starts Node, CLI or an SDK itself.
#[allow(dead_code)]
#[path = "../src/external_runtime.rs"]
mod external_runtime;
// The production policy only needs this error interface. Keeping the build
// helper independent of product IPC avoids introducing a product-side command.
#[allow(dead_code)]
mod protocol {
    #[derive(Debug)]
    pub struct NativeError {
        pub kind: &'static str,
        pub message: &'static str,
    }
    impl NativeError {
        pub fn new(kind: &'static str, message: &'static str) -> Self {
            Self { kind, message }
        }
    }
    pub type NativeResult<T> = Result<T, NativeError>;
}
use std::{collections::BTreeMap, fs, path::PathBuf};

fn main() {
    if let Err(error) = plan() {
        eprintln!("Owned signed-runtime probe plan unavailable: {error}");
        std::process::exit(1);
    }
}
fn plan() -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("expected resource root and new private data directory".into());
    }
    let resources = fs::canonicalize(&args[0]).map_err(|_| "resource root unavailable")?;
    let data = PathBuf::from(&args[1]);
    if !data.is_absolute() {
        return Err("expected absolute private data directory".into());
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&data)
        .map_err(|_| "private probe directory must be new")?;
    let data = fs::canonicalize(data).map_err(|_| "private directory unavailable")?;
    let node = resources.join("runtime/node");
    let cli = resources.join("cli/lark-cli");
    let worker = resources.join("worker/src/client/worker.mjs");
    let runtime = external_runtime::ExternalRuntime::prepare(&data, &node, &cli, &worker)
        .map_err(|_| "production isolation unavailable")?;
    let root = external_runtime::owned_root(&data, external_runtime::RuntimeKind::Feishu)
        .map_err(|_| "private CLI root unavailable")?;
    let mut cli_env = BTreeMap::<String, String>::new();
    for (key, name) in [
        ("HOME", "home"),
        ("TMPDIR", "tmp"),
        ("TMP", "tmp"),
        ("TEMP", "tmp"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("LARKSUITE_CLI_CONFIG_DIR", "config"),
    ] {
        cli_env.insert(key.into(), root.join(name).to_string_lossy().into_owned());
    }
    for (key, value) in [
        ("PATH", "/usr/bin:/bin"),
        ("LANG", "en_US.UTF-8"),
        ("LC_ALL", "en_US.UTF-8"),
        ("NO_COLOR", "1"),
    ] {
        cli_env.insert(key.into(), value.into());
    }
    // These version/V8/SQLite checks have no reason to access the network.
    let sandbox = runtime.sandbox + "(deny network*)\n";
    println!(
        "{}",
        serde_json::json!({
            "schemaVersion":1,
            "sandbox":sandbox,
            "node":{"binary":node,"cwd":runtime.node.cwd,"environment":runtime.environment},
            "cli":{"binary":cli,"cwd":root.join("cwd"),"environment":cli_env}
        })
    );
    Ok(())
}
