//! The CLI policy controls issuance. The credential actually read back controls
//! access. A legacy snapshot has never opted into Bearer compatibility.
use super::*;

pub(super) fn dpop_mode(c: &V) -> &'static str {
    if c["dpopMode"] == "preferred" && !pinned(c) {
        "preferred"
    } else {
        "required"
    }
}

pub(super) fn bearer(v: &V) -> bool {
    s(&v["tokenType"]).eq_ignore_ascii_case("Bearer")
}

pub(super) fn pinned(c: &V) -> bool {
    let r = &c["refresh"];
    c["dpopPinned"] == true
        || s(&r["tokenType"]).eq_ignore_ascii_case("DPoP")
        // Before compatibility was added, an interrupted login could leave
        // an existing bound account with only a provisional receipt.
        || (c.get("dpopMode").is_none() && c["accountAlias"].is_string() && !bearer(r))
}

pub(super) fn select_login_policy(c: &mut V, strict: bool) {
    let bound = pinned(c);
    if bound {
        // Keep this fact across an interrupted exchange replacing refresh.
        c["dpopPinned"] = json!(true);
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
    } else if v["dpopKeyProvider"] != "software-file" || v["dpopKeySecurityLevel"] != "L3" {
        Some("dpop_provider")
    } else {
        None
    }
}

/// Common check for the coordinator and native model bridge. Callers also
/// check profile isolation, identity, consent, scopes and task permissions.
pub fn verified_feishu_protection(c: &V) -> bool {
    let r = &c["refresh"];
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
        if !fresh_login && preferred && (!established || !bearer(data)) {
            return Some("dpop_binding_mismatch");
        }
        if bearer(data) && fresh_login {
            // CLI 1.0.100 writes the token before reporting success. Match
            // the receipt, not just a possibly stale user record for this app.
            let r = &c["refresh"];
            if r["status"] != "reported"
                || s(&r["expiresAt"]).is_empty()
                || r["expiresAt"] != data["expiresAt"]
                || r["issued"] != data["refreshTokenPresent"]
            {
                return Some("dpop_readback");
            }
        }
        None
    }
}
