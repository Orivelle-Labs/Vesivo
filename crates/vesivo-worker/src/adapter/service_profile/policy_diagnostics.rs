//! Pin diagnostic categories to the fixed CLI, without exposing paths, key
//! names, output text, account identifiers, or arbitrary error messages.
use super::*;

const CATEGORIES: &[(&[u8], &str)] = &[
    (b"failed to prepare key storage lock", "fixture_dpop_mkdir"),
    (b"failed to acquire key storage lock", "fixture_dpop_lock"),
    (
        b"timed out waiting for key storage lock",
        "fixture_dpop_busy",
    ),
    (b"failed to release key storage lock", "fixture_dpop_unlock"),
    (b"cannot resolve symlinks", "fixture_dpop_path"),
    (b"LARKSUITE_CLI_DATA_DIR", "fixture_dpop_data"),
    (b"probe DPoP metadata storage", "fixture_dpop_meta_write"),
    (
        b"read DPoP metadata storage probe",
        "fixture_dpop_meta_read",
    ),
    (
        b"clean up DPoP metadata storage probe",
        "fixture_dpop_meta_delete",
    ),
    (b"windows-platform-ksp", "fixture_dpop_platform"),
    (b"windows-software-ksp", "fixture_dpop_software"),
    (b"software-file", "fixture_dpop_file"),
    (b"failed to save DPoP policy", "fixture_dpop_save"),
    (b"failed to load config", "fixture_dpop_load"),
    (b"DPoP key storage is unavailable", "fixture_dpop_storage"),
    (b"Access is denied", "fixture_dpop_denied"),
];

pub(in crate::adapter) fn diagnose(
    name: &str,
    result: &std::result::Result<Output, Fault>,
) -> Result<()> {
    if name != "requireDpop" {
        return Ok(());
    }
    let stage = match result {
        Err(Fault::Spawn) => "fixture_dpop_spawn",
        Err(Fault::Interrupted) => "fixture_dpop_interrupted",
        Ok(out) if out.exit == Some(0) => return Ok(()),
        Ok(out) => CATEGORIES
            .iter()
            .find(|(needle, _)| {
                [&out.stderr, &out.stdout]
                    .iter()
                    .any(|bytes| bytes.windows(needle.len()).any(|part| part == *needle))
            })
            .map_or("fixture_dpop_exit", |(_, stage)| *stage),
    };
    Err(transport_error(stage))
}

pub(super) fn failure(error: Error, executed: bool) -> Error {
    let known = matches!(
        error.kind.as_str(),
        "fixture_dpop_spawn" | "fixture_dpop_interrupted" | "fixture_dpop_exit"
    ) || CATEGORIES.iter().any(|(_, kind)| error.kind == *kind);
    if known {
        error
    } else {
        transport_error(if executed {
            "fixture_dpop_after"
        } else {
            "fixture_dpop_before"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_expose_only_fixed_categories_and_success_needs_no_stdout() {
        let mut out = Output{
            stdout:Zeroizing::new(Vec::new()),stderr:Zeroizing::new(b"DPoP key storage is unavailable: failed to acquire key storage lock /private-fixture".to_vec()),exit:Some(1)
        };
        let err = diagnose("requireDpop", &Ok(out)).unwrap_err();
        assert_eq!(failure(err, true).kind, "fixture_dpop_lock");
        out = Output {
            stdout: Zeroizing::new(Vec::new()),
            stderr: Zeroizing::new(b"DPoP set to required".to_vec()),
            exit: Some(0),
        };
        assert!(diagnose("requireDpop", &Ok(out)).is_ok());
        assert!(diagnose("authStatus", &Err(Fault::Spawn)).is_ok());
        assert_eq!(
            failure(transport_error("sensitive"), false).kind,
            "fixture_dpop_before"
        );
        assert_eq!(
            failure(transport_error("sensitive"), true).kind,
            "fixture_dpop_after"
        );
    }
}
