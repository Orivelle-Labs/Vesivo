//! The coordinator names an operation and, at most, a candidate UUID. Only the
//! process owning the CLI profile resolves its paths and reads its configuration.
use super::*;
use crate::platform;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DIRECTORIES: [&str; 8] = [
    "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
];

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum ProfileAction {
    HasConfig,
    ReadConfig,
    Probe,
    CreateSlot,
    DiscardSlot,
    Reset,
    Clear,
}

fn check_base(root: &Path) -> Result<()> {
    for dir in [
        root.join("external"),
        root.join("external/v1"),
        feishu_directory(root, None),
    ] {
        platform::check_private_dir(dir)?;
    }
    Ok(())
}

fn checked_directory(root: &Path, slot: Option<Uuid>) -> Result<PathBuf> {
    check_base(root)?;
    let base = feishu_directory(root, slot);
    if slot.is_some() {
        platform::check_private_dir(&base)?;
    }
    platform::check_private_dir(base.join("config"))?;
    Ok(base)
}

fn create_slot(root: &Path, slot: Uuid) -> Result<()> {
    check_base(root)?;
    let dir = feishu_directory(root, Some(slot));
    platform::create_private_dir(&dir)?;
    for name in DIRECTORIES {
        if let Err(e) = platform::create_private_dir(dir.join(name)) {
            let _ = fs::remove_dir_all(&dir);
            return Err(e.into());
        }
    }
    Ok(())
}

fn read_config(path: &Path) -> Result<V> {
    let config = preparation::managed(path)?;
    let proof = preparation::proof(&config);
    let app = &config["apps"][0];
    // Never mirror a CLI document or unbounded strings across the host
    // boundary. In particular the credential field can contain plain text.
    if !valid_mode(&app["dpopMode"]) || (cfg!(windows) && proof.is_none()) {
        return Err(safe_error("storage"));
    }
    Ok(json!({"appId":app["appId"],"dpopMode":app["dpopMode"],"proof":proof}))
}

fn valid_mode(v: &V) -> bool {
    v.is_null() || matches!(v.as_str(), Some("" | "preferred" | "disabled" | "required"))
}

fn validate_readback(value: &V) -> bool {
    let id = s(&value["appId"]);
    allowed_fields(value, &["appId", "dpopMode", "proof"])
        && app_id(&value["appId"])
        && value.get("dpopMode").is_some_and(valid_mode)
        && value.get("proof").is_some_and(|proof| {
            (!cfg!(windows) && proof.is_null()) || s(proof) == preparation::config_marker(id)
        })
}

/// Execute one authenticated, local profile request. The root is supplied by
/// the owning process, never by the request. Before deleting a profile, the
/// owner must clean up its non-file storage (HKCU and KSP on Windows). None
/// means all profiles belonging to this dedicated service, Some only that
/// candidate. Preserve the files if the owner cannot confirm cleanup.
pub fn feishu_profile_operation(
    root: &Path,
    request: &V,
    cleanup: impl FnOnce(Option<Uuid>) -> Result<()>,
) -> Result<V> {
    use ProfileAction::*;
    if !allowed_fields(request, &["operation", "slot"]) || !request["operation"].is_string() {
        return Err(safe_error("validation"));
    }
    let action: ProfileAction = serde_json::from_value(request["operation"].clone())
        .map_err(|_| safe_error("validation"))?;
    let slot = match &request["slot"] {
        V::Null => None,
        V::String(id) => Some(
            Uuid::parse_str(id)
                .ok()
                .filter(|uuid| !uuid.is_nil() && uuid.to_string() == *id)
                .ok_or_else(|| safe_error("validation"))?,
        ),
        _ => return Err(safe_error("validation")),
    };
    match action {
        HasConfig | ReadConfig | Probe => {
            let dir = checked_directory(root, slot)?.join("config");
            let path = dir.join("config.json");
            match action {
                HasConfig => {
                    return match fs::symlink_metadata(path) {
                        Ok(_) => Ok(V::Bool(true)),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(V::Bool(false)),
                        Err(_) => fail("storage", "无法核对现有独立配置，未开始新的准备。"),
                    };
                }
                ReadConfig => return read_config(&path),
                _ => {
                    let probe = dir.join(format!(".write-probe-{}", Uuid::new_v4()));
                    drop(platform::create_private_file(&probe)?);
                    fs::remove_file(probe)?;
                }
            }
        }
        CreateSlot => create_slot(root, slot.ok_or_else(|| safe_error("validation"))?)?,
        DiscardSlot => {
            if slot.is_none() {
                return Err(safe_error("validation"));
            }
            let dir = checked_directory(root, slot)?;
            cleanup(slot)?;
            fs::remove_dir_all(dir)?;
        }
        Reset | Clear => {
            if slot.is_some() {
                return Err(safe_error("validation"));
            }
            let base = feishu_directory(root, None);
            let mut present = true;
            for path in [
                root.join("external"),
                root.join("external/v1"),
                base.clone(),
            ] {
                match platform::check_owned_dir(path) {
                    Ok(()) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        present = false;
                        break;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            cleanup(None)?;
            if present {
                fs::remove_dir_all(&base)?;
            }
            if matches!(action, Reset) {
                for name in DIRECTORIES {
                    platform::create_private_dir_all(base.join(name))?;
                }
            }
        }
    }
    Ok(V::Bool(true))
}

impl Service {
    pub(super) fn profile_action(&self, action: ProfileAction, slot: Option<Uuid>) -> Result<V> {
        let request = json!({"operation":action,"slot":slot});
        #[cfg(windows)]
        let result = self.host.call("profile", request)?;
        #[cfg(not(windows))]
        let result = feishu_profile_operation(&self.root, &request, |_| Ok(()))?;
        let valid = match action {
            ProfileAction::HasConfig => result.is_boolean(),
            ProfileAction::ReadConfig => validate_readback(&result),
            _ => result == true,
        };
        if !valid {
            return Err(safe_error("protocol"));
        }
        Ok(result)
    }

    pub(super) fn read_profile(&self) -> Result<V> {
        self.profile_action(ProfileAction::ReadConfig, self.cli_slot()?)
    }

    pub(super) fn configured_app(&self) -> Result<String> {
        Ok(s(&self.read_profile()?["appId"]).to_owned())
    }

    pub(super) fn has_config(&self) -> Result<bool> {
        Ok(self.profile_action(ProfileAction::HasConfig, self.cli_slot()?)? == true)
    }

    #[cfg(test)]
    pub(super) fn selected_directory(&self) -> Result<PathBuf> {
        checked_directory(&self.root, self.cli_slot()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_validation_rejects_extra_fields_and_stale_or_invalid_proofs() {
        let marker = preparation::config_marker("cli_synthetic");
        let clean = json!({"appId":"cli_synthetic","dpopMode":"required","proof":marker});
        assert!(validate_readback(&clean));
        for (field, value) in [
            ("appId", json!("cli_foreign")),
            ("proof", json!("")),
            ("dpopMode", json!("other")),
            ("dpopMode", json!({"mode":"required"})),
            ("appSecret", json!("synthetic")),
            ("users", json!([])),
        ] {
            let mut response = clean.clone();
            response[field] = value;
            assert!(!validate_readback(&response));
        }
        for field in ["appId", "dpopMode", "proof"] {
            let mut response = clean.clone();
            remove(&mut response, field);
            assert!(!validate_readback(&response));
        }
    }
}
