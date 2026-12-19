use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../../..");
    let pins: serde_json::Value =
        serde_json::from_slice(&fs::read(manifest.join("source-pins.json")).unwrap()).unwrap();
    for pin in pins["files"].as_array().unwrap() {
        let path = root.join(pin["path"].as_str().unwrap());
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(path).expect("pinned project source unavailable");
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            pin["sha256"].as_str().unwrap(),
            "pinned project source changed"
        );
    }
    let source = fs::read_to_string(root.join("src-tauri/src/codex.rs")).unwrap();
    let mut generated = String::from(
        "use crate::protocol::{NativeError, NativeResult};\nuse serde_json::{Value,json};\nuse sha2::{Digest,Sha256};\nuse std::{collections::BTreeSet,fs::{self,File},io::{Read,Write},path::{Path,PathBuf}};\nuse std::os::unix::fs::{OpenOptionsExt,PermissionsExt};\nstruct Scratch { path: PathBuf }\n",
    );
    let mut blocks = Vec::new();
    for (start, end) in [
        ("pub const VERSION:", "\nconst INSTALLATION:"),
        ("const EXECUTABLE:", "\npub(crate) const MAX_LINE:"),
        (
            "const PLANNER_EFFORT:",
            "\npub(crate) const INSTRUCTION_ID:",
        ),
        ("fn unsupported()", "\nfn unsupported_planner_effort("),
        ("fn unsupported_stage(", "\nfn setup_process_stage<"),
        (
            "#[derive(Clone, Copy)]\npub(crate) enum ProtocolReason",
            "\n// This is the exact private bridge allowlist.",
        ),
        ("pub(crate) fn protocol_error(", "\npub(crate) fn invalid("),
        ("fn storage(", "\nfn digest("),
        ("pub(crate) fn invalid(", "\npub(crate) fn stopped("),
        ("pub fn valid_model(", "\nfn safe_id("),
        ("fn write_private(", "\nstruct Scratch {"),
        ("const DISABLED_FEATURES:", "\nfn profile("),
        ("fn profile_settings(", "\nfn sanitized_catalog("),
        (
            "fn sanitized_catalog(",
            "\nfn model_supports_planner_effort(",
        ),
        ("fn startup_arguments(", "\nfn startup_check("),
        ("fn hash_binary(", "\nfn read_configuration("),
        (
            "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\nenum StartupFailureClass",
            "\nfn validate_live_requirements(",
        ),
    ] {
        let offset = source.find(start).expect("pinned block start missing");
        let length = source[offset..]
            .find(end)
            .expect("pinned block end missing");
        let block = &source[offset..offset + length];
        generated.push_str(block);
        generated.push('\n');
        blocks.push(serde_json::json!({"anchor":start,"sha256":format!("{:x}",Sha256::digest(block.as_bytes()))}));
    }
    // Wrappers expose only the production no-model/no-MCP one-shot path.
    generated.push_str(r#"
pub(crate) fn executable() -> &'static str { EXECUTABLE }
pub(crate) fn sdk_file_hash() -> NativeResult<String> { hash_binary(Path::new(EXECUTABLE)) }
pub(crate) fn arguments(scratch: &Path) -> NativeResult<Vec<String>> {
    let (args, _) = profile_settings(&BTreeSet::new(), &Scratch { path: scratch.to_owned() }, None)?;
    startup_arguments(&args)
}
pub(crate) fn output_class(output: &Value) -> &'static str {
    if validate_startup_output(output).is_ok() { return "startup_configuration_accepted"; }
    if let Some(error) = output.get("error") {
        return match classify_startup_failure(error) {
            StartupFailureClass::ConfigFileRead => "config_file_read",
            StartupFailureClass::ConfigLoad => "config_load",
            StartupFailureClass::CloudConfig => "cloud_config",
            StartupFailureClass::Other => "other_startup_error",
            StartupFailureClass::ManagedPreferencesSync => "managed_preferences_sync",
            StartupFailureClass::AuthPolicy => "auth_policy",
            StartupFailureClass::OwnedHome => "owned_home",
            StartupFailureClass::InstructionFile => "instruction_file",
        };
    }
    "startup_configuration_rejected"
}
"#);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("production_pure.rs"), generated).unwrap();
    fs::write(
        out.join("extracted-blocks.json"),
        serde_json::to_vec(&blocks).unwrap(),
    )
    .unwrap();
    println!("cargo:rerun-if-changed=source-pins.json");
    println!("cargo:rerun-if-changed=build.rs");
}
