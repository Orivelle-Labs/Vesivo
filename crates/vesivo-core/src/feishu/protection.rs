//! The CLI policy controls issuance. The credential actually read back controls
//! access. A legacy snapshot has never opted into Bearer compatibility.
use super::*;

pub(super) fn dpop_mode(c: &V) -> &'static str {
    if (c["dpopMode"] == "preferred" && !pinned(c)) || preferred_receipt(c) {
        "preferred"
    } else {
        "required"
    }
}

// Only a successful, correlated device-code exchange may supersede a pin.
// In particular, cancelling or losing the CLI response leaves the old
// credential policy in force, even if the profile was already switched.
pub(super) fn preferred_receipt(c: &V) -> bool {
    c["preferredGrant"] == "exchanging"
        && c["refresh"]["status"] == "reported"
        && c["refresh"]["loginTag"].is_string()
}

pub(super) fn bearer(v: &V) -> bool {
    s(&v["tokenType"]).eq_ignore_ascii_case("Bearer")
}

// Only the pinned CLI's exact provider/level pairs are usable. The isolated
// Mac runtime intentionally accepts only its software-file signer.
fn supported_provider(windows: bool, provider: &str, level: &str) -> bool {
    matches!((provider, level), ("software-file", "L3"))
        || windows
            && matches!(
                (provider, level),
                ("windows-platform-ksp", "L1") | ("windows-software-ksp", "L2")
            )
}

// A fresh grant can change protection. An existing grant must continue
// with its original provider, including after the userInfo refresh.
pub(super) fn same_protection(previous: &V, next: &V) -> bool {
    bearer(previous) == bearer(next)
        && previous["dpopKeyProvider"] == next["dpopKeyProvider"]
        && previous["dpopKeySecurityLevel"] == next["dpopKeySecurityLevel"]
}

pub(super) fn retain_protection_floor(receipt: &mut V, previous: &V) {
    if cfg!(windows) {
        let level = previous
            .get("minimumDpopLevel")
            .unwrap_or(&previous["dpopKeySecurityLevel"]);
        if matches!(s(level), "L1" | "L2") {
            receipt["minimumDpopLevel"] = level.clone();
        }
    }
}

fn maintains_protection(receipt: &V, next: &V) -> bool {
    match receipt
        .get("minimumDpopLevel")
        .or_else(|| receipt.get("previousDpopLevel"))
    {
        Some(v) if v == "L1" => next["dpopKeySecurityLevel"] == "L1",
        Some(v) if v == "L2" => matches!(s(&next["dpopKeySecurityLevel"]), "L1" | "L2"),
        Some(_) => false,
        None => true,
    }
}

pub(super) fn pinned(c: &V) -> bool {
    let r = &c["refresh"];
    c["dpopPinned"] == true
        || r.get("minimumDpopLevel").is_some()
        || s(&r["tokenType"]).eq_ignore_ascii_case("DPoP")
        // Before compatibility was added, an interrupted login could leave
        // an existing bound account with only a provisional receipt.
        || (c.get("dpopMode").is_none() && c["accountAlias"].is_string() && !bearer(r))
}

pub(super) fn select_login_policy(c: &mut V, strict: bool) {
    let bound = pinned(c);
    remove(c, "preferredGrant");
    if bound {
        // Keep this fact across an interrupted exchange replacing refresh.
        c["dpopPinned"] = json!(true);
        if !strict {
            c["preferredGrant"] = json!("requested");
        }
    }
    // Starting or cancelling a new grant must not bless a legacy Bearer.
    if bearer(&c["refresh"]) && !verified_feishu_protection(c) {
        c["refresh"]["status"] = json!("not_verified");
    }
    remove(&mut c["refresh"], "loginTag");
    c["dpopMode"] = json!(if strict || bound {
        "required"
    } else {
        "preferred"
    });
}

pub(super) fn protection_issue(v: &V, allow_bearer: bool) -> Option<&'static str> {
    if bearer(v) {
        if !allow_bearer {
            return Some("dpop_unbound");
        }
        // A real Bearer status has no key metadata. Never reinterpret a
        // broken, missing or inconsistent binding as an unbound session.
        return ["dpopKeyStatus", "dpopKeyProvider", "dpopKeySecurityLevel"]
            .iter()
            .any(|k| !v[*k].is_null())
            .then_some("dpop_metadata");
    }
    if !s(&v["tokenType"]).eq_ignore_ascii_case("dpop") {
        Some("dpop_metadata")
    } else if v["dpopKeyStatus"] == "missing" || v["dpopKeyStatus"] == "unavailable" {
        Some("dpop_key_unavailable")
    } else if v["dpopKeyStatus"] != "available"
        || s(&v["dpopKeyProvider"]).is_empty()
        || s(&v["dpopKeySecurityLevel"]).is_empty()
    {
        Some("dpop_metadata")
    } else if !supported_provider(
        cfg!(windows),
        s(&v["dpopKeyProvider"]),
        s(&v["dpopKeySecurityLevel"]),
    ) {
        Some("dpop_provider")
    } else {
        None
    }
}

/// Common check for the coordinator and native model bridge. Callers also
/// check profile isolation, identity, consent, scopes and task permissions.
pub fn verified_feishu_protection(c: &V) -> bool {
    let r = &c["refresh"];
    if !maintains_protection(r, r) {
        return false;
    }
    match c.get("dpopMode") {
        None => protection_issue(r, false).is_none(),
        Some(m) if m == "required" => protection_issue(r, false).is_none(),
        Some(m) if m == "preferred" => {
            !pinned(c)
                && bearer(r)
                && r["status"] == "local_metadata"
                && protection_issue(r, true).is_none()
        }
        _ => false,
    }
}

impl Service {
    pub(crate) fn preferred_login(&self, op: Operation) -> bool {
        dpop_mode(&self.connection) == "preferred"
            || (matches!(op, Operation::Authorize | Operation::Extend)
                && self.connection["preferredGrant"] == "requested")
    }

    pub(super) fn login_status(&self) -> Result<V> {
        let preferred = dpop_mode(&self.connection) == "preferred";
        self.cli("authStatus", &json!({"preferred":preferred}))
    }

    pub(super) fn login_protection_issue(
        &self,
        data: &V,
        fresh_login: bool,
    ) -> Option<&'static str> {
        let c = &self.connection;
        let preferred = dpop_mode(c) == "preferred";
        let established = verified_feishu_protection(c);
        let allow_bearer = preferred && (fresh_login || established && bearer(&c["refresh"]));
        if let Some(issue) = protection_issue(data, allow_bearer) {
            if fresh_login && bearer(data) {
                return Some("dpop_readback");
            }
            return Some(issue);
        }
        let previous = &c["refresh"];
        // Remember the Windows provider floor across a verified Bearer grant.
        // It applies again as soon as another DPoP credential is issued.
        let new_bearer = fresh_login && bearer(data);
        if (!new_bearer && !maintains_protection(previous, data))
            || (!bearer(data) && !maintains_protection(c, data))
            || (!fresh_login && established && !same_protection(previous, data))
        {
            return Some("dpop_binding_mismatch");
        }
        if !fresh_login && preferred && (!established || !bearer(data)) {
            return Some("dpop_binding_mismatch");
        }
        if new_bearer {
            // CLI 1.0.100 writes the token before reporting success. Match
            // the receipt, not just a possibly stale user record for this app.
            if previous["status"] != "reported"
                || s(&previous["expiresAt"]).is_empty()
                || previous["expiresAt"] != data["expiresAt"]
                || !previous["issued"].is_boolean()
                || previous["issued"] != data["refreshTokenPresent"]
            {
                return Some("dpop_readback");
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_platforms_exact_dpop_provider_level_pairs_are_accepted() {
        for (provider, allowed) in [
            ("windows-platform-ksp", "L1"),
            ("windows-software-ksp", "L2"),
            ("software-file", "L3"),
            ("macos-keychain", ""),
            ("linux-tpm", ""),
            ("windows-platform-ksp ", ""),
            ("unknown", ""),
        ] {
            for level in ["L1", "L2", "L3", "L4"] {
                assert_eq!(supported_provider(true, provider, level), level == allowed);
                assert_eq!(
                    supported_provider(false, provider, level),
                    provider == "software-file" && level == "L3"
                );
                let c = json!({"dpopMode":"required","refresh":{
                    "tokenType":"DPoP","dpopKeyStatus":"available",
                    "dpopKeyProvider":provider,"dpopKeySecurityLevel":level}});
                assert_eq!(
                    verified_feishu_protection(&c),
                    level == allowed && (cfg!(windows) || provider == "software-file")
                );
            }
        }
    }

    #[test]
    fn refresh_preserves_the_provider_and_reauthorization_cannot_lower_its_level() {
        let bound = |provider: &str, level: &str| {
            json!({
            "tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":provider,
            "dpopKeySecurityLevel":level})
        };
        let tpm = bound("windows-platform-ksp", "L1");
        let software = bound("windows-software-ksp", "L2");
        let file = bound("software-file", "L3");
        assert!(same_protection(&tpm, &tpm));
        assert!(!same_protection(&tpm, &software));
        assert!(!same_protection(&software, &file));
        let minimum = json!({"minimumDpopLevel":"L2"});
        assert!(maintains_protection(&minimum, &tpm));
        assert!(maintains_protection(&minimum, &software));
        assert!(!maintains_protection(&minimum, &file));
        assert!(!maintains_protection(
            &minimum,
            &json!({"tokenType":"Bearer"})
        ));
        let mut receipt = json!({"status":"reported"});
        retain_protection_floor(&mut receipt, &tpm);
        if cfg!(windows) {
            assert!(maintains_protection(&receipt, &tpm));
            assert!(!maintains_protection(&receipt, &software));
            assert!(pinned(&json!({"refresh":receipt})));
        } else {
            assert!(receipt.get("minimumDpopLevel").is_none());
        }
    }
}
