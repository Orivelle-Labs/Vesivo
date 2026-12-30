//! Feishu identity, user-mediated setup, narrowly scoped external tools.
//! No platform credentials are stored in SQLite or sent in a state event.
use crate::diagnostics::{Code, Operation, Stage};
use crate::*;
use std::{collections::HashSet, fs, io::Read};
use url::Url;
mod calendar;
mod connection;
pub(crate) mod document_scopes;
mod extension;
mod preparation;
mod profile;
use profile::ProfileAction;
pub use profile::feishu_profile_operation;
mod protection;
pub use protection::verified_feishu_protection;
use protection::*;
mod replacement;
use replacement::SelectionEnd;
pub(crate) use replacement::pending_instance;
#[cfg(test)]
mod tests;
mod tools;

const PROFILE: &str = "vesivo-owned-v1";
/// The original directory remains the default. Only a coordinator-generated
/// UUID can select another private CLI home, never a renderer-supplied path.
pub fn feishu_directory(root: &Path, slot: Option<uuid::Uuid>) -> PathBuf {
    let base = root.join("external/v1/feishu");
    match slot {
        Some(id) => base.join(format!("app-{id}")),
        None => base,
    }
}

/// The only server value accepted into connection diagnostics. Fail closed on
/// unknown header formats, including a literal empty x-tt-logid.
pub fn valid_feishu_log_id(value: &str) -> bool {
    (20..=64).contains(&value.len())
        && value.as_bytes()[..14].iter().all(u8::is_ascii_digit)
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
}
const CHAT_READ: &str = "im:chat:read";
const MESSAGE_READ: &str = "im:message";
const DIRECT_READ: &str = "im:message.p2p_msg:get_as_user";
const GROUP_READ: &str = "im:message.group_msg:get_as_user";
pub(crate) const MESSAGE_SEARCH: &str = "search:message";
pub(crate) const REACTION_READ: &str = "im:message.reactions:read";
pub(crate) const REACTION_WRITE: &str = "im:message.reactions:write_only";
// Sign-in always asks for reaction access. Existing message collection can
// still work when an older grant is missing only that context.
pub(crate) const INBOX_SCOPES: &[&str] = &[CHAT_READ, MESSAGE_READ, DIRECT_READ, GROUP_READ];
pub(crate) const READ_SCOPES: &[&str] = &[
    CHAT_READ,
    MESSAGE_READ,
    DIRECT_READ,
    GROUP_READ,
    REACTION_READ,
];
const TOOL_SCOPES: &[(&str, &[&str])] = &[
    ("reactions", &[REACTION_READ]),
    ("message_search", &[MESSAGE_SEARCH]),
    ("documents", &["docx:document:readonly"]),
    (
        "document_media",
        &[
            "docs:document.media:download",
            "docs:permission.member:auth",
        ],
    ),
    ("legacy_docs", &["docs:doc:readonly"]),
    ("spreadsheets", &["sheets:spreadsheet:readonly"]),
    ("bases", &["bitable:app:readonly"]),
    (
        "cloud_files",
        &["drive:file:download", "docs:permission.member:auth"],
    ),
    ("presentations", &["slides:presentation:read"]),
    ("presentation_images", &["slides:presentation:screenshot"]),
    ("wiki_nodes", &["wiki:node:read"]),
    ("reply", &["im:message.send_as_user"]),
    (
        "calendar_read",
        &["calendar:calendar.free_busy:read", "calendar:calendar:read"],
    ),
    (
        "calendar_create",
        &[
            "calendar:calendar.event:create",
            "calendar:calendar.event:read",
            "calendar:calendar:read",
        ],
    ),
    (
        "calendar_invite",
        &[
            "calendar:calendar.event:update",
            "calendar:calendar.event:read",
        ],
    ),
];
fn contains(list: &V, value: &str) -> bool {
    items(list).iter().any(|x| x == value)
}
fn allowed_fields(v: &V, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
}
fn remove(v: &mut V, k: &str) {
    if let Some(o) = v.as_object_mut() {
        o.remove(k);
    }
}
fn valid_id(v: &V, prefix: &str) -> bool {
    s(v).strip_prefix(prefix).is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
}
fn app_id(v: &V) -> bool {
    s(v).strip_prefix("cli_").is_some_and(|x| {
        (1..=120).contains(&x.len()) && x.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}
fn uuid(v: &V) -> bool {
    s(v).len() == 36 && uuid::Uuid::parse_str(s(v)).is_ok()
}
fn token(t: &str) -> bool {
    (8..=128).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn official_url(url: &str) -> Option<Url> {
    let u = Url::parse(url).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.fragment().is_some()
    {
        return None;
    }
    match u.host_str()? {
        "open.feishu.cn" if u.path() == "/page/cli" => Some(u),
        "accounts.feishu.cn" if u.path().starts_with("/oauth/") => Some(u),
        _ => None,
    }
}
fn doc_url(url: &str) -> Option<Url> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?;
    (u.scheme() == "https"
        && (host == "feishu.cn" || host.ends_with(".feishu.cn"))
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && u.query().is_none()
        && u.fragment().is_none())
    .then_some(u)
}
pub(crate) fn wiki_source_node(url: &str) -> Option<String> {
    let u = doc_url(url)?;
    let node = u.path().strip_prefix("/wiki/")?;
    (u.as_str() == url && token(node)).then(|| node.to_owned())
}
pub(crate) fn valid_document_source(id: &str, url: &str) -> bool {
    token(id)
        && doc_url(url)
            .is_some_and(|u| u.path() == format!("/docx/{id}") || wiki_source_node(url).is_some())
}
pub fn valid_timezone(t: &str) -> bool {
    if t.is_empty()
        || t.len() > 100
        || t.split('/').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        })
    {
        return false;
    }
    #[cfg(windows)]
    {
        // Windows has no system zoneinfo tree. Match the IANA key exactly
        // even though the bundled index also accepts case-insensitive input.
        jiff_tzdb::get(t).is_some_and(|(name, data)| name == t && data.starts_with(b"TZif"))
    }
    #[cfg(not(windows))]
    {
        let mut magic = [0; 4];
        fs::File::open(Path::new("/usr/share/zoneinfo").join(t))
            .and_then(|mut f| f.read_exact(&mut magic))
            .is_ok()
            && &magic == b"TZif"
    }
}
fn eligible_scope(granted: &V, scope: &str) -> bool {
    contains(granted, scope)
        || document_scopes::alternatives(scope)
            .iter()
            .any(|other| contains(granted, other))
        || scope.starts_with("calendar:") && contains(granted, "calendar:calendar")
        || matches!(
            scope,
            "calendar:calendar:read"
                | "calendar:calendar.free_busy:read"
                | "calendar:calendar.event:read"
        ) && contains(granted, "calendar:calendar:readonly")
}
fn granted_capabilities(granted: &V) -> Vec<&'static str> {
    TOOL_SCOPES
        .iter()
        .filter_map(|(key, scopes)| {
            scopes
                .iter()
                .all(|scope| eligible_scope(granted, scope))
                .then_some(*key)
        })
        .collect()
}
fn retained_scopes(granted: &V) -> Vec<String> {
    let mut out = READ_SCOPES
        .iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>();
    for scope in items(granted).iter().map(s) {
        if (TOOL_SCOPES.iter().any(|(_, a)| a.contains(&scope))
            || matches!(
                scope,
                "calendar:calendar" | "calendar:calendar:readonly" | REACTION_WRITE
            ))
            && !out.iter().any(|x| x == scope)
        {
            out.push(scope.to_string());
        }
    }
    out
}
#[test]
fn message_search_is_separate_from_sign_in_and_other_tool_permissions() {
    assert!(!READ_SCOPES.contains(&MESSAGE_SEARCH));
    let ask = json!(["message_search"]);
    assert_eq!(
        tool_scopes(&json!([]), &ask).unwrap(),
        [READ_SCOPES, &[MESSAGE_SEARCH]].concat()
    );
    let extended = tool_scopes(&json!([MESSAGE_SEARCH]), &json!(["documents"])).unwrap();
    assert_eq!(extended.iter().filter(|s| *s == MESSAGE_SEARCH).count(), 1);
    assert!(!extended.iter().any(|s| s == "im:message.send_as_user"));
    assert!(tool_scopes(&json!([]), &json!(["search:message"])).is_err());
}
#[test]
fn reaction_write_permission_is_only_preserved_when_already_granted() {
    let ask = json!(["reactions"]);
    let first = tool_scopes(&json!([]), &ask).unwrap();
    assert_eq!(first, READ_SCOPES);
    let expanded = tool_scopes(
        &json!([REACTION_WRITE, REACTION_READ, REACTION_WRITE]),
        &ask,
    )
    .unwrap();
    assert_eq!(expanded, [READ_SCOPES, &[REACTION_WRITE]].concat());
}
fn tool_scopes(granted: &V, capabilities: &V) -> Result<Vec<String>> {
    let mut out = retained_scopes(granted);
    // A broader document grant may satisfy a read today but be outside the
    // renewal allowlist. For a selected capability request the narrow scope
    // unless the scopes we actually carry forward already cover it.
    let retained = json!(out);
    let mut seen = HashSet::new();
    if !(1..=TOOL_SCOPES.len()).contains(&items(capabilities).len()) {
        return Err(safe_error("validation"));
    }
    for name in items(capabilities) {
        let scopes = TOOL_SCOPES
            .iter()
            .find(|(k, _)| name == k)
            .ok_or_else(|| safe_error("validation"))?
            .1;
        if !seen.insert(s(name)) {
            return Err(safe_error("validation"));
        }
        for &scope in scopes {
            if !eligible_scope(&retained, scope) && !out.iter().any(|x| x == scope) {
                out.push(scope.to_string());
            }
        }
    }
    Ok(out)
}
fn success(data: V) -> V {
    json!({"ok":true,"kind":"success","identity":"user","data":data})
}
fn denied(kind: &str) -> V {
    json!({"ok":false,"kind":kind})
}
fn kind(v: &V) -> &str {
    v["kind"].as_str().unwrap_or("protocol")
}

#[derive(Default)]
pub(crate) struct Feishu {
    job: Option<Job>,
    extension_notice: Option<&'static str>,
}
struct Job {
    epoch: u64,
    session: String,
    due: i64,
    action: Action,
}
enum Action {
    Restore,
    Begin { extension: Option<Vec<String>> },
    Provision { recovering: bool },
    Poll(V),
    Complete,
    Waiting { saved: bool, poll: LoginWait },
}
impl Service {
    #[cfg(test)]
    fn feishu_root(&self) -> PathBuf {
        feishu_directory(&self.root, None)
    }
    fn independent_ready(&self) -> bool {
        self.external_profile["state"] == "ready"
            && self.external_profile["profile"] == PROFILE
            && self.connection["profile"] == PROFILE
            && self.connection["profileInstance"] == self.profile_instance
            && self.connection["independentStorageAccepted"] == true
    }
    pub(crate) fn require_owned(&self) -> Result<()> {
        if self.external_profile["state"] != "ready" || self.external_profile["profile"] != PROFILE
        {
            return fail(
                "unsupported",
                "Vesivo 独立运行保护未就绪，连接已停止；不会使用本机其他程序的配置或登录。",
            );
        }
        Ok(())
    }
    pub(crate) fn verified_connection(&self) -> bool {
        self.independent_ready()
            && self.connection["identityState"] == "verified"
            && verified_feishu_protection(&self.connection)
    }
    pub(crate) fn require_identity(&self) -> Result<()> {
        self.require_owned()?;
        if !self.verified_connection() || self.active_key()?.is_empty() {
            return fail("auth", "请先为 Vesivo 独立连接并核对本人身份及登录凭据。");
        }
        Ok(())
    }
    fn running_connection(&self) -> Result<()> {
        if self.cancelled() || self.sleeping || self.maintenance {
            return fail("process", "操作已取消。");
        }
        if !self.independent_ready() {
            return Err(safe_error("permission"));
        }
        Ok(())
    }
    fn cli(&self, name: &str, p: &V) -> Result<V> {
        self.running_connection()?;
        let r = self.host.call(
            "cli",
            json!({"name":name,"params":p,"slot":self.cli_slot()?}),
        )?;
        if r["ok"] == true
            && r["identity"] != "user"
            && !matches!(name, "beginLogin" | "completeLogin")
        {
            return Ok(
                json!({"ok":false,"kind":"protocol","resultUnknown":matches!(name,"sendText"|"replyText"|"addMessageReaction"|"createEvent"|"inviteAttendees")}),
            );
        }
        Ok(r)
    }
    pub(crate) fn feishu(&mut self, name: &str, p: &V) -> Result<V> {
        let result = match name {
            "identify" => self.identify(),
            "groupMuteStatus" if p["chatIds"] == json!([]) => Ok(success(json!({}))),
            "searchMentions" if !contains(&self.connection["scopeGranted"], MESSAGE_SEARCH) => {
                Ok(denied("permission"))
            }
            "searchMentions" | "listChats" | "listMessages" | "groupMuteStatus"
            | "groupMessageType" | "messageReadStatus" | "messageReactions" | "cloudLegacy"
            | "cloudSheets" | "cloudValues" | "cloudTables" | "cloudFields" | "cloudRecords"
            | "cloudView" | "cloudSlides" | "cloudSlidePicture" | "cloudFile" | "cloudBlocks"
            | "cloudMedia" | "cloudWiki" | "documentMeta" | "documentBody" | "getMessage"
            | "messageImage" | "sendText" | "replyText" | "addMessageReaction" | "authStatus" => {
                self.cli(name, p)
            }
            _ => Err(safe_error("unsupported")),
        }?;
        if result["ok"] != true && s(&result["subtype"]).starts_with("dpop_") {
            // Keep the original operation receipt, especially unknown writes.
            // A failed proof must also stop later background reads.
            self.login_failure(&result)?;
        } else if name == "searchMentions"
            && result["ok"] != true
            && (contains(&result["missingScopes"], MESSAGE_SEARCH)
                || matches!(
                    s(&result["subtype"]),
                    "missing_scope" | "token_scope_insufficient" | "app_scope_not_applied"
                ))
        {
            self.search_scope_denied()?;
        }
        Ok(result)
    }
    fn identify(&self) -> Result<V> {
        self.identify_login(None)
    }
    fn identify_login(&self, expected: Option<&str>) -> Result<V> {
        let receipt = &self.connection["refresh"];
        let tag = receipt["loginTag"].as_str();
        let fresh_login = receipt["status"] == "reported" && tag.is_some();
        self.auth_step(Stage::Readback);
        let mut status = self.login_status()?;
        if status["ok"] != true {
            return Ok(status);
        }
        if expected.is_some() || fresh_login {
            // Retry one stale local read, never the device code. A matching
            // preferred login can use its new Bearer response immediately.
            let app = self.configured_app()?;
            let matches_user = |data: &V| {
                expected.is_none_or(|user| data["userOpenId"] == user)
                    && tag.is_none_or(|v| v == digest(&json!([app, data["userOpenId"]])))
            };
            if fresh_login
                && status["data"]["appId"] == app
                && bearer(&status["data"])
                && (!matches_user(&status["data"])
                    || self.login_protection_issue(&status["data"], true).is_some())
            {
                self.auth_step(Stage::Reread);
                status = self.login_status()?;
                if status["ok"] != true {
                    return Ok(status);
                }
            }
            if status["data"]["appId"] != app
                || !matches_user(&status["data"])
                || self.connection["authorizationApp"] != app
            {
                return Ok(json!({"ok":false,"kind":"auth","reason":"login_identity_mismatch"}));
            }
        }
        if self.replacing_app() && !self.candidate_matches(&status["data"]["appId"]) {
            return Ok(json!({"ok":false,"kind":"auth","reason":"login_identity_mismatch"}));
        }
        // The pinned CLI checks the local binding even for needs_refresh.
        // Do not attempt a protected API call with an unverified local status.
        if let Some(issue) = self.login_protection_issue(&status["data"], fresh_login) {
            return Ok(json!({"ok":false,"kind":"auth","subtype":issue}));
        }
        if !fresh_login && expected.is_none() && bearer(&status["data"]) {
            // A previous Bearer grant authorizes only the app and user that
            // completed it, even if another local login also says preferred.
            let saved = if self.connection["pendingBinding"].is_object() {
                self.connection["pendingBinding"].clone()
            } else {
                self.binding()?
            };
            if saved["appId"] != status["data"]["appId"]
                || saved["userOpenId"] != status["data"]["userOpenId"]
            {
                return Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_readback"}));
            }
        }
        self.auth_token_type(&status["data"]);
        self.auth_step(Stage::Identity);
        let info = self.cli("userInfo", &json!({}))?;
        if info["ok"] != true {
            return Ok(info);
        }
        let mut data = info["data"].clone();
        if data["userOpenId"] != status["data"]["userOpenId"]
            || !valid_id(&data["userOpenId"], "ou_")
            || s(&data["tenantId"]).is_empty()
        {
            return Ok(denied("protocol"));
        }
        if status["data"]["status"] == "needs_refresh" {
            self.auth_step(Stage::Refresh);
            let fresh = self.login_status()?;
            if fresh["ok"] != true {
                return Ok(fresh);
            }
            if fresh["data"]["appId"] != status["data"]["appId"]
                || fresh["data"]["userOpenId"] != status["data"]["userOpenId"]
            {
                return Ok(denied("protocol"));
            }
            if fresh["data"]["status"] != "ready" {
                return Ok(denied("auth"));
            }
            if let Some(issue) = protection_issue(&fresh["data"], bearer(&status["data"])) {
                return Ok(json!({"ok":false,"kind":"auth","subtype":issue}));
            }
            if !same_protection(&status["data"], &fresh["data"]) {
                return Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_binding_mismatch"}));
            }
            status = fresh;
        }
        for key in [
            "appId",
            "scopes",
            "brand",
            "refreshTokenPresent",
            "refreshExpiresAt",
            "tokenType",
            "dpopKeyStatus",
            "dpopKeyProvider",
            "dpopKeySecurityLevel",
        ] {
            if let Some(value) = status["data"].get(key) {
                data[key] = value.clone();
            }
        }
        data["accessExpiresAt"] = status["data"]["expiresAt"].clone();
        data["configInstance"] = json!(self.binding_instance());
        Ok(success(data))
    }
    fn wiki_request(&self, source: &str) -> Result<V> {
        let node = wiki_source_node(source).ok_or_else(|| safe_error("validation"))?;
        let r = self.cli("resolveWiki", &json!({"sourceUrl":source,"nodeToken":node}))?;
        if r["ok"] != true {
            return Ok(r);
        }
        let d = &r["data"];
        if d["sourceType"] != "wiki"
            || d["sourceUrl"] != source
            || d["nodeToken"] != node
            || !valid_document_source(s(&d["documentId"]), source)
            || !d["title"].is_string()
            || s(&d["title"]).encode_utf16().count() > 1000
        {
            return fail("protocol", "资料解析未返回可核对的文档来源。");
        }
        Ok(r)
    }
    fn resolve_wiki(&mut self, p: &V) -> Result<V> {
        self.require_identity()?;
        let url = s(&p["sourceUrl"]);
        if p["confirm"] != true || wiki_source_node(url).is_none() {
            return fail("validation", "请明确选择一个规范的飞书知识库链接。");
        }
        let key = self.active_key()?;
        let epoch = self.epoch;
        let current = |me: &Self| -> Result<()> {
            me.running_connection()?;
            me.require_identity()?;
            if me.epoch != epoch || me.active_key()? != key {
                return fail("process", "资料解析已取消。");
            }
            if !contains(&me.connection["scopeGranted"], "wiki:node:read") {
                return fail("permission", "请先为当前本人连接授权知识库节点读取能力。");
            }
            Ok(())
        };
        current(self)?;
        let result = (|| {
            self.assert_current_binding()?;
            current(self)?;
            let r = self.wiki_request(url)?;
            current(self)?;
            if r["ok"] != true {
                if kind(&r) == "unsupported" {
                    return fail("unsupported", "该知识库节点不是当前支持的新版文档。");
                }
                return Err(safe_error(kind(&r)));
            }
            Ok(r["data"].clone())
        })();
        self.changed()?;
        result
    }
}
