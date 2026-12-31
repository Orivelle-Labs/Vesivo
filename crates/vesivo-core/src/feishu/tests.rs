//! End-to-end synthetic Host tests: no external login, network, vault or CLI.
use super::*;
mod extension;
mod preferred;
mod profile;
mod reactions;
mod replacement;
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst},
};
const NOW: i64 = 1_790_000_000_000;
const APP: &str = "cli_syntheticSaved";
const SECRET: &str = "SYNTHETIC_NOT_FOR_SNAPSHOT";
const OWNER: &str = "ou_fixture_owner";
const LOGIN_EXPIRY: &str = "2026-12-26T12:00:00+08:00";
const WIKI: &str = "https://fixture.feishu.cn/wiki/wikiNodeFixture01";
const DOC: &str = "doc_fixture000";
const CAL: &str = "fixture@group.calendar.feishu.cn";

fn config() -> V {
    json!({"apps":[{"name":"vesivo","appId":APP,"brand":"feishu","appSecret":{"source":"keychain","id":format!("appsecret:{APP}")},"dpopMode":"required","users":[]}]})
}
fn scopes() -> V {
    let mut scopes = json!(READ_SCOPES);
    scopes.as_array_mut().unwrap().extend(
        [
            "im:message.send_as_user",
            "docx:document:readonly",
            "calendar:calendar",
            "wiki:node:read",
        ]
        .map(|x| json!(x)),
    );
    scopes
}
fn status() -> V {
    success(
        json!({"appId":APP,"brand":"feishu","userOpenId":OWNER,"status":"ready","scopes":scopes(),"refreshTokenPresent":true,"refreshExpiresAt":"new","tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3"}),
    )
}
fn bearer_status() -> V {
    success(
        json!({"appId":APP, "brand":"feishu", "userOpenId":OWNER, "status":"ready",
        "scopes":scopes(), "expiresAt":LOGIN_EXPIRY, "refreshTokenPresent":true,
        "refreshExpiresAt":"2026-12-31T12:00:00+08:00", "tokenType":"Bearer"}),
    )
}
fn event_args() -> V {
    json!({"calendarId":CAL,"summary":"Synthetic meeting","startTime":"2026-11-24T10:00:00+08:00","endTime":"2026-11-24T10:30:00+08:00","timeZone":"Asia/Shanghai","attendeeIds":["ou_fixture_peer"]})
}
fn event() -> V {
    success(
        json!({"calendarId":CAL,"eventId":"event_a","summary":"Synthetic meeting","startTimeSec":1795485600,"endTimeSec":1795487400,"timeZone":"Asia/Shanghai","endTimeZone":"Asia/Shanghai"}),
    )
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[derive(Default)]
struct Mock {
    unbound: AtomicBool,
    root: PathBuf,
    config: PathBuf,
    profile_calls: Mutex<Vec<V>>,
    counter: AtomicU64,
    now: AtomicI64,
    cancelled: AtomicBool,
    cancel_after: Mutex<String>,
    ops: Mutex<Vec<String>>,
    cli_slots: Mutex<Vec<(String, V)>>,
    login_scopes: Mutex<Vec<V>>,
    responses: Mutex<HashMap<String, VecDeque<Result<V>>>>,
    secure: Mutex<HashMap<String, String>>,
}
impl Mock {
    #[cfg(windows)]
    fn issued(&self, request: &V, response: V) -> V {
        assert!(uuid(&request["device_code"]));
        if response["client_secret"].is_null() {
            return response;
        }
        let app = &response["client_id"];
        let record =
            json!({"stage":"created","appId":app,"storedByService":true,"createdAtMs":self.now()});
        self.secure
            .lock()
            .unwrap()
            .insert(s(&request["attemptId"]).to_owned(), record.to_string());
        json!({"client_id":app,"storedByService":true})
    }
    fn respond(&self, name: &str, response: Result<V>) {
        self.responses
            .lock()
            .unwrap()
            .entry(name.to_owned())
            .or_default()
            .push_back(response);
    }
    fn count(&self, name: &str) -> usize {
        self.ops
            .lock()
            .unwrap()
            .iter()
            .filter(|x| x.as_str() == name)
            .count()
    }
    fn write(&self, v: &V) {
        Self::write_config(&self.config, v);
    }
    fn write_config(path: &Path, v: &V) {
        use std::io::Write;
        let mut file = if path.try_exists().unwrap() {
            fs::OpenOptions::new()
                .truncate(true)
                .write(true)
                .open(path)
                .unwrap()
        } else {
            crate::platform::create_private_file(path).unwrap()
        };
        file.write_all(v.to_string().as_bytes()).unwrap();
    }
}
impl Host for Mock {
    fn now(&self) -> i64 {
        self.now.load(SeqCst)
    }
    fn id(&self) -> String {
        format!(
            "00000000-0000-4000-8000-{:012x}",
            self.counter.fetch_add(1, SeqCst)
        )
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(SeqCst)
    }
    fn profile_ready(&self) -> bool {
        true
    }
    fn emit(&self, event: V) {
        let snapshot = event.to_string();
        for private in [
            SECRET,
            "deviceCode",
            "device_code",
            "SYNTHETIC_USER_CODE",
            "pendingBinding",
            "profileInstance",
            "savedConfigurationAuthorization",
            "previousConnection",
            "cliSlot",
            "authorizationApp",
            "loginTag",
            "preferredGrant",
            "previousDpopLevel",
        ] {
            assert!(!snapshot.contains(private), "private field {private}");
        }
    }
    fn call(&self, kind: &str, p: V) -> Result<V> {
        if kind == "profile" {
            self.profile_calls.lock().unwrap().push(p.clone());
            #[cfg(windows)]
            if p["operation"] == "commitSlot" {
                assert!(uuid(&p["slot"]));
                return Ok(V::Bool(true));
            }
            return feishu_profile_operation(&self.root, &p, |_| Ok(()));
        }
        #[cfg(windows)]
        {
            assert!(!p.to_string().contains(SECRET));
            if matches!(kind, "registration" | "credential") {
                assert!(uuid(&p["attemptId"]) && p.get("slot").is_some());
            }
        }
        let name = match kind {
            "credential" => s(&p["operation"]),
            "cli" => s(&p["name"]),
            "registration" => s(&p["action"]),
            _ => panic!("unexpected transport"),
        };
        self.ops.lock().unwrap().push(name.to_owned());
        if kind == "cli" {
            self.cli_slots
                .lock()
                .unwrap()
                .push((name.to_owned(), p["slot"].clone()));
            if name == "beginLogin" {
                self.login_scopes
                    .lock()
                    .unwrap()
                    .push(p["params"]["scopes"].clone());
            }
        }
        if *self.cancel_after.lock().unwrap() == name {
            self.cancelled.store(true, SeqCst);
        }
        if let Some(r) = self
            .responses
            .lock()
            .unwrap()
            .get_mut(name)
            .and_then(|v| v.pop_front())
        {
            #[cfg(windows)]
            if name == "poll" {
                return r.map(|response| self.issued(&p, response));
            }
            return r;
        }
        let a = &p["params"];
        let id = s(&p["attemptId"]);
        let file = if let Some(slot) = p["slot"].as_str() {
            assert!(uuid(&p["slot"]));
            self.config
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join(format!("app-{slot}/config/config.json"))
        } else {
            self.config.clone()
        };
        Ok(match name {
            "get" => json!(self.secure.lock().unwrap().get(id)),
            "set" => {
                self.secure
                    .lock()
                    .unwrap()
                    .insert(id.to_owned(), s(&p["value"]).to_owned());
                V::Null
            }
            "delete" => {
                self.secure.lock().unwrap().remove(id);
                V::Null
            }
            #[cfg(windows)]
            "begin" => {
                let pending = json!({"stage":"awaiting_browser","deviceCode":self.id(),
                    "url":"https://open.feishu.cn/page/cli?user_code=SYNTHETIC_USER_CODE&lpv=1.0.100&ocv=1.0.100&from=cli",
                    "expiresAtMs":self.now()+600_000,"intervalSec":1});
                self.secure
                    .lock()
                    .unwrap()
                    .insert(id.to_owned(), pending.to_string());
                pending
            }
            #[cfg(not(windows))]
            "begin" => {
                json!({"device_code":"SYNTHETIC_CODE","user_code":"SYNTHETIC_USER_CODE","expire_in":600,"interval":1})
            }
            #[cfg(windows)]
            "poll" => self.issued(&p, json!({"client_id":APP,"client_secret":SECRET})),
            #[cfg(not(windows))]
            "poll" => json!({"client_id":APP,"client_secret":SECRET}),
            "configInit" => {
                #[cfg(windows)]
                {
                    assert!(uuid(&a["attemptId"]) && a.get("appSecret").is_none());
                    let secure = self.secure.lock().unwrap();
                    let record = parse(&secure[s(&a["attemptId"])]).unwrap();
                    assert_eq!(record["appId"], a["appId"]);
                    assert_eq!(record["storedByService"], true);
                }
                #[cfg(not(windows))]
                assert_eq!(a["appSecret"], SECRET);
                assert!(
                    self.secure
                        .lock()
                        .unwrap()
                        .values()
                        .any(|v| parse(v).unwrap()["stage"] == "created")
                );
                let mut value = config();
                value["apps"][0]["appId"] = a["appId"].clone();
                value["apps"][0]["appSecret"]["id"] =
                    json!(format!("appsecret:{}", s(&a["appId"])));
                Self::write_config(&file, &value);
                success(json!({}))
            }
            "requireDpop" | "preferDpop" => {
                let mut value: V =
                    serde_json::from_slice(&fs::read(file.clone()).unwrap()).unwrap();
                value["apps"][0]["dpopMode"] = json!(if name == "requireDpop" {
                    "required"
                } else {
                    "preferred"
                });
                Self::write_config(&file, &value);
                success(json!({}))
            }
            "beginLogin" => {
                let reference = if cfg!(windows) {
                    self.id()
                } else {
                    "synthetic-only".to_owned()
                };
                json!({"ok":true,"type":"pending","deviceCode":reference,"url":"https://accounts.feishu.cn/oauth/v1/authorize?user_code=mock","expiresIn":60})
            }
            "completeLogin" => {
                json!({"ok":true,"type":"complete","userOpenId":OWNER,"displayName":"本人","granted":scopes(),"missing":[],"refreshIssued":true,"expiresAt":LOGIN_EXPIRY})
            }
            "authStatus" => {
                let value: V = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
                assert_eq!(
                    a["preferred"] == true,
                    value["apps"][0]["dpopMode"] == "preferred"
                );
                let mut current = if self.unbound.load(SeqCst) {
                    bearer_status()
                } else {
                    status()
                };
                current["data"]["appId"] = value["apps"][0]["appId"].clone();
                if p["slot"].is_string() {
                    current["data"]["scopes"] = json!(READ_SCOPES);
                }
                current
            }
            "userInfo" => {
                success(json!({"userOpenId":OWNER,"tenantId":"fixture","displayName":"本人"}))
            }
            "resolveWiki" => success(
                json!({"documentId":DOC,"nodeToken":"wikiNodeFixture01","sourceType":"wiki","sourceUrl":WIKI,"title":"合成资料"}),
            ),
            "documentMeta" => success(json!({"documentId":DOC,"title":"合成资料","revision":4})),
            "documentBody" => success(json!({"content":"合成资料🙂，节奏很重要。"})),
            "getCalendar" => success(json!({"calendarId":CAL,"type":"primary","role":"owner"})),
            "freeBusy" => {
                assert_eq!(a["userId"], OWNER);
                assert_eq!(a["verifiedOwnerPrimary"], true);
                success(json!({"userId":OWNER,"busy":[]}))
            }
            "createEvent" => {
                assert!(uuid(&a["idempotencyKey"]));
                success(json!({"eventId":"event_a"}))
            }
            "getEvent" => event(),
            "inviteAttendees" => {
                assert_eq!(a["eventId"], "event_a");
                success(json!({"accepted":true}))
            }
            "listAttendees" => success(
                json!({"attendees":[{"userId":"ou_fixture_peer","rsvpStatus":"needs_action"}],"hasMore":false}),
            ),
            _ => panic!("unexpected operation {name}"),
        })
    }
}
fn fixture() -> (Temp, Arc<Mock>, Service) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local")
        .join(format!("feishu-test-{}", uuid::Uuid::new_v4()));
    crate::platform::create_private_dir_all(root.join("external/v1/feishu/config")).unwrap();
    let root = root.canonicalize().unwrap();
    let host = Arc::new(Mock {
        root: root.clone(),
        config: root.join("external/v1/feishu/config/config.json"),
        ..Default::default()
    });
    host.now.store(NOW, SeqCst);
    let service = Service::open(&root, host.clone()).unwrap();
    (Temp(root), host, service)
}
fn call(me: &mut Service, method: &str, p: V) -> V {
    let mut request = json!({"requestId":me.id(),"method":method,"params":p});
    if !method.starts_with("diagnostics.") {
        request["expectedRevision"] = json!(me.revision().unwrap());
    }
    let r = me.handle(&request, method == "runtime.startup");
    assert_eq!(r["ok"], true, "{method} {:?}", r["error"]);
    r["data"].clone()
}
fn prepare(me: &mut Service) {
    call(
        me,
        "connection.prepare",
        json!({"acceptIndependentStorage":true}),
    );
    call(me, "connection.start", json!({"mode":"create"}));
    me.connection_tick().unwrap();
}
fn login(me: &mut Service) {
    prepare(me);
    assert_eq!(me.connection["oauthState"], "waiting_browser");
    assert!(
        s(&call(me, "connection.openBrowser", json!({}))["effect"]["openOfficialUrl"])
            .starts_with("https://open.feishu.cn/page/cli?")
    );
    me.connection_tick().unwrap();
    assert_eq!(me.connection["configState"], "ready");
    assert!(
        s(&call(me, "connection.openBrowser", json!({}))["effect"]["openOfficialUrl"])
            .starts_with("https://accounts.feishu.cn/oauth/")
    );
    call(me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    assert!(!me.verified_connection());
    call(me, "connection.confirmIdentity", json!({}));
    assert!(me.verified_connection());
}

#[test]
fn first_login_on_explicit_consent_then_passive_restart_and_single_silent_restore() {
    let (dir, host, mut me) = fixture();
    call(&mut me, "runtime.startup", json!({}));
    assert!(host.ops.lock().unwrap().is_empty());
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"create"}))
            .is_err()
    );
    login(&mut me);
    assert_eq!(host.count("begin"), 1);
    assert_eq!(host.count("poll"), 1);
    assert_eq!(host.count("configInit"), 1);
    assert_eq!(host.count("beginLogin"), 1);
    let key = me.active_key().unwrap();
    drop(me);
    host.ops.lock().unwrap().clear();
    let mut me = Service::open(&dir.0, host.clone()).unwrap();
    assert!(host.ops.lock().unwrap().is_empty());
    assert_eq!(me.connection["identityState"], "unverified");
    call(&mut me, "runtime.startup", json!({}));
    assert_eq!(me.connection["identityState"], "restoring");
    for _ in 0..3 {
        me.tick().unwrap();
        call(&mut me, "runtime.startup", json!({}));
    }
    assert_eq!(*host.ops.lock().unwrap(), ["authStatus", "userInfo"]);
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(me.connection_view(false)["canOpenBrowser"], false);
    call(&mut me, "connection.disconnect", json!({}));
    drop(me);
    host.ops.lock().unwrap().clear();
    let mut me = Service::open(&dir.0, host.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(host.ops.lock().unwrap().is_empty());
    assert!(!me.verified_connection());
}
#[test]
fn missing_configuration_or_dpop_never_mutates_a_background_login() {
    for missing in [true, false] {
        let (dir, host, mut me) = fixture();
        login(&mut me);
        drop(me);
        if missing {
            fs::remove_file(&host.config).unwrap();
        } else {
            let mut c = config();
            c["apps"][0]["dpopMode"] = json!("preferred");
            host.write(&c);
        }
        host.ops.lock().unwrap().clear();
        let mut me = Service::open(&dir.0, host.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.tick().unwrap();
        assert!(!me.verified_connection());
        assert_eq!(me.connection["oauthState"], "needs_authorization");
        assert!(!me.connection_busy());
        assert!(host.ops.lock().unwrap().is_empty());
    }
}
#[test]
fn unknown_registration_cannot_restart_and_late_creation_can_only_recover_the_same_attempt() {
    let (_dir, h, mut me) = fixture();
    h.respond("begin", Err(safe_error("network")));
    prepare(&mut me);
    assert_eq!(me.connection["configState"], "recovery_required");
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"create"}))
            .is_err()
    );
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    me.connection_tick().unwrap();
    assert_eq!(h.count("begin"), 1);
    assert_eq!(h.count("configInit"), 0);
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    let attempt = me.connection["attemptId"].clone();
    *h.cancel_after.lock().unwrap() = "poll".to_owned();
    me.connection_tick().unwrap();
    h.cancelled.store(false, SeqCst);
    assert_eq!(h.count("configInit"), 0);
    assert_eq!(me.connection["configState"], "recovery_required");
    let p = json!({"attemptId":attempt,"confirm":true});
    assert_eq!(
        me.connection_handle("connection.archivePreparation", &p)
            .unwrap_err()
            .kind,
        "permission"
    );
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["attemptId"], attempt);
    assert_eq!(h.count("begin"), 1);
    assert_eq!(h.count("poll"), 1);
    assert_eq!(h.count("configInit"), 1);
}
#[test]
fn registration_backoff_denial_expiry_and_brand_do_not_save_or_retry_creation() {
    for (out, state) in [
        (json!({"error":"access_denied"}), "declined_by_owner"),
        (json!({"error":"invalid_grant"}), "expired"),
        (
            json!({"user_info":{"tenant_brand":"lark"}}),
            "needs_authorization",
        ),
    ] {
        let (_dir, h, mut me) = fixture();
        prepare(&mut me);
        h.respond("poll", Ok(json!({"error":"slow_down"})));
        h.respond("poll", Ok(out));
        me.connection_tick().unwrap();
        h.now.fetch_add(5999, SeqCst);
        me.connection_tick().unwrap();
        assert_eq!(h.count("poll"), 1);
        h.now.fetch_add(1, SeqCst);
        me.connection_tick().unwrap();
        assert_eq!(h.count("poll"), 2);
        assert_eq!(me.connection["oauthState"], state);
        assert_eq!(me.connection["configState"], "recovery_required");
        assert_eq!(h.count("configInit"), 0);
    }
}
#[test]
fn archive_retains_recovery_material_and_requires_explicit_separate_creation() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    let attempt = me.connection["attemptId"].clone();
    let p = json!({"attemptId":attempt,"confirm":true});
    assert!(
        me.connection_handle("connection.archivePreparation", &p)
            .is_err()
    );
    call(&mut me, "connection.cancel", json!({}));
    let req = json!({"requestId":me.id(),"method":"connection.archivePreparation","params":p,"expectedRevision":me.revision().unwrap()});
    let record = h.secure.lock().unwrap().clone();
    let r = me.handle(&req, false);
    assert_eq!(r["ok"], true, "{r:?}");
    assert_eq!(h.count("begin"), 1);
    assert_eq!(h.count("delete"), 0);
    assert_eq!(*h.secure.lock().unwrap(), record);
    assert_eq!(
        me.get("preparationArchives", V::Null).unwrap()[0]["attemptId"],
        attempt
    );
    assert_eq!(me.handle(&req, false)["duplicate"], true);
    call(&mut me, "connection.start", json!({"mode":"create"}));
    me.connection_tick().unwrap();
    assert_eq!(h.count("begin"), 2);
    assert_ne!(me.connection["attemptId"], attempt);
    assert_eq!(me.handle(&req, false)["error"]["kind"], "conflict");
}
#[test]
fn interrupted_local_save_requires_separate_verified_authorization() {
    let (dir, h, mut me) = fixture();
    prepare(&mut me);
    h.respond("delete", Err(safe_error("storage")));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["configState"], "recovery_required");
    h.ops.lock().unwrap().clear();
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert_eq!(me.connection["oauthState"], "needs_authorization");
    assert_eq!(
        s(&me.connection["savedConfigurationAuthorization"]).len(),
        64
    );
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert!(h.ops.lock().unwrap().is_empty());
    let mut bad = config();
    bad["apps"][0]["appSecret"] = json!(SECRET);
    h.write(&bad);
    call(&mut me, "connection.start", json!({"mode":"create"}));
    me.tick().unwrap();
    assert_eq!(me.connection["configState"], "recovery_required");
    assert!(h.ops.lock().unwrap().is_empty());
    let mut changed = config();
    changed["apps"][0]["dpopMode"] = json!("preferred");
    h.write(&changed);
    call(
        &mut me,
        "connection.start",
        json!({"mode":"create","requireDpop":true}),
    );
    me.tick().unwrap();
    assert_eq!(*h.ops.lock().unwrap(), ["requireDpop", "beginLogin"]);
    call(&mut me, "connection.complete", json!({}));
    me.tick().unwrap();
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    assert_eq!(h.count("configInit"), 0);
    assert_eq!(h.count("begin"), 0);
    assert_eq!(h.count("delete"), 1);
}
#[test]
fn saved_configuration_rejects_symlinks_hardlinks_unsafe_modes_and_extensions() {
    #[cfg(unix)]
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, h, mut me) = fixture();
    prepare(&mut me);
    call(&mut me, "connection.cancel", json!({}));
    h.ops.lock().unwrap().clear();
    for (key, v) in [
        ("appSecret", json!(SECRET)),
        ("appSecret", json!({"source":"file","id":"elsewhere"})),
        ("brand", json!("lark")),
        ("users", json!([{"userOpenId":[],"userName":"name"}])),
        ("dpopMode", json!("future")),
        ("future", json!(true)),
    ] {
        let mut c = config();
        c["apps"][0][key] = v;
        h.write(&c);
        assert_eq!(
            me.connection_handle("connection.start", &json!({"mode":"restore"}))
                .unwrap_err()
                .kind,
            "storage"
        );
    }
    h.write(&config());
    #[cfg(unix)]
    {
        fs::set_permissions(&h.config, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            me.connection_handle("connection.start", &json!({"mode":"restore"}))
                .is_err()
        );
        fs::set_permissions(&h.config, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let alias = dir.0.join("copy");
    fs::hard_link(&h.config, &alias).unwrap();
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"restore"}))
            .is_err()
    );
    fs::remove_file(&h.config).unwrap();
    #[cfg(unix)]
    symlink(&alias, &h.config).unwrap();
    #[cfg(windows)]
    crate::platform::create_private_dir(&h.config).unwrap();
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"restore"}))
            .is_err()
    );
    assert!(h.ops.lock().unwrap().is_empty());
}
#[test]
fn dpop_consent_never_applies_to_an_app_replaced_while_the_browser_was_open() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    assert_eq!(me.connection["oauthState"], "waiting_browser");
    h.ops.lock().unwrap().clear();
    let mut other = config();
    other["apps"][0]["appId"] = json!("cli_other");
    h.write(&other);
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["oauthState"], "needs_authorization");
    assert!(!me.verified_connection() && !me.connection_busy());
    assert!(h.ops.lock().unwrap().is_empty());
}
#[test]
fn dpop_legacy_hints_never_guess_an_issuance_error_or_restart_authorization() {
    for legacy in [false, true] {
        let (dir, h, mut me) = fixture();
        login(&mut me);
        if legacy {
            me.connection["identityState"] = json!("unverified");
            me.connection["oauthState"] = json!("needs_authorization");
            me.connection["reason"] =
                json!("当前飞书登录未绑定 DPoP 密钥。请重新授权以启用请求保护。");
        } else {
            me.connection["refresh"]["tokenType"] = json!("Bearer");
        }
        me.changed().unwrap();
        drop(me);
        h.ops.lock().unwrap().clear();
        let mut me = Service::open(&dir.0, h.clone()).unwrap();
        call(&mut me, "runtime.startup", json!({}));
        me.tick().unwrap();
        let view = me.connection_view(false);
        assert_eq!(
            view["dpopFailure"],
            if legacy { "unknown" } else { "saved" }
        );
        assert_eq!(view["readReady"], false);
        assert!(h.ops.lock().unwrap().is_empty());
    }
}
#[test]
fn dpop_existing_login_repairs_only_the_saved_app_with_explicit_authorization() {
    let (dir, h, mut me) = fixture();
    login(&mut me);
    let attempt = me.connection["attemptId"].clone();
    let key = me.active_key().unwrap();
    let mut legacy = status();
    legacy["data"]["tokenType"] = json!("Bearer");
    h.respond("authStatus", Ok(legacy));
    h.ops.lock().unwrap().clear();
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    assert_eq!(me.connection_view(false)["dpopFailure"], "saved");
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus"]);
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    me.tick().unwrap();
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus"]);
    assert!(!me.verified_connection());
    fs::remove_file(&h.config).unwrap();
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"reauthorize"}))
            .is_err()
    );
    let mut wrong = config();
    wrong["apps"][0]["appId"] = json!("cli_other");
    h.write(&wrong);
    assert!(
        me.connection_handle("connection.start", &json!({"mode":"reauthorize"}))
            .is_err()
    );
    assert_eq!(*h.ops.lock().unwrap(), ["authStatus"]);
    let mut old = config();
    old["apps"][0]["dpopMode"] = json!("preferred");
    h.write(&old);
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    assert_eq!(
        *h.ops.lock().unwrap(),
        ["authStatus", "requireDpop", "beginLogin"]
    );
    assert_eq!(me.connection["oauthState"], "waiting_browser");
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert!(me.verified_connection());
    assert_eq!(me.active_key().unwrap(), key);
    assert_eq!(me.connection["attemptId"], attempt);
    assert!(me.connection_view(false).get("dpopFailure").is_none());
    assert_eq!(h.count("begin") + h.count("configInit"), 0);
}
#[test]
fn dpop_issuance_failure_on_first_connection_does_not_replay_or_register_again() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    let attempt = me.connection["attemptId"].clone();
    h.ops.lock().unwrap().clear();
    h.respond("completeLogin",Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","message":SECRET,"hint":SECRET})));
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    let view = me.connection_view(false);
    assert_eq!(view["dpopFailure"], "issuance");
    assert!(s(&view["reason"]).contains("本次授权"));
    assert!(!view.to_string().contains(SECRET));
    assert!(!me.connection.to_string().contains(SECRET));
    assert!(!me.verified_connection() && !me.connection_busy());
    assert_eq!(view["readReady"], false);
    assert_eq!(view["canOpenBrowser"], false);
    assert!(view.get("canRecheckDpop").is_none());
    me.tick().unwrap();
    assert_eq!(*h.ops.lock().unwrap(), ["completeLogin"]);
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["attemptId"], attempt);
    assert_eq!(*h.ops.lock().unwrap(), ["completeLogin", "beginLogin"]);
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["identityState"], "awaiting_confirmation");
    assert!(!me.verified_connection());
    call(&mut me, "connection.confirmIdentity", json!({}));
    assert!(me.verified_connection());
}
#[test]
fn diagnostic_authorization_tracks_the_exact_failed_session_and_never_the_cli_payload() {
    let (dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    let auth = call(&mut me, "connection.openBrowser", json!({}));
    assert!(auth["effect"]["openOfficialUrl"].is_string());
    h.respond("completeLogin",Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued","message":SECRET,"hint":"raw-command","requestId":"not-a-platform-id","token":"forbidden"})));
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    let id = me.connection_view(false)["diagnosticId"].clone();
    assert!(uuid(&id));
    let session = me.connection["sessionId"].clone();
    let view = call(&mut me, "diagnostics.list", json!({}));
    assert_eq!(items(&view["records"]).len(), 1);
    let first = &view["records"][0];
    assert_eq!(first["id"], id);
    assert_eq!(first["code"], "dpop_required");
    assert_eq!(first["warn"], true);
    let full = s(&first["summary"]);
    for label in [
        "已请求打开授权页",
        "仅返回 Bearer",
        "读取本机登录  未执行",
        "核对本人身份  未执行",
        "bearer_issued",
        "本次未提供",
        "1.0.100",
    ] {
        assert!(full.contains(label), "{label} missing in {full}");
    }
    let raw: String = me
        .db
        .query_row(
            "SELECT group_concat(value) FROM settings WHERE key GLOB 'diagnostics.*'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    for v in [
        SECRET,
        "raw-command",
        APP,
        OWNER,
        "user_code",
        "synthetic-only",
        "not-a-platform-id",
        "forbidden",
        s(&session),
    ] {
        assert!(!raw.contains(v));
        assert!(!view.to_string().contains(v));
    }
    assert_eq!(h.count("authStatus"), 0);
    drop(me);
    let mut me = Service::open(&dir.0, h.clone()).unwrap();
    assert_eq!(me.connection_view(false)["diagnosticId"], id);
    h.now.fetch_add(1000, SeqCst);
    call(&mut me, "connection.start", json!({"mode":"reauthorize"}));
    assert!(me.connection_view(false)["diagnosticId"].is_null());
    me.connection_tick().unwrap();
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","message":SECRET})),
    );
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    let latest = call(&mut me, "diagnostics.list", json!({}));
    let second = &latest["records"][0];
    assert_ne!(second["id"], id);
    assert_eq!(second["id"], me.connection_view(false)["diagnosticId"]);
    assert!(!second.to_string().contains("Bearer"));
    let exported = call(
        &mut me,
        "diagnostics.export",
        json!({"id":id,"confirm":true}),
    );
    assert_eq!(exported, json!({"summary":full}));
    assert!(!exported.to_string().contains(s(&second["number"])));
    let cleared = call(
        &mut me,
        "diagnostics.clear",
        json!({"version":latest["version"],"confirm":true}),
    );
    assert_eq!(cleared["records"], json!([]));
    assert!(me.connection_view(false)["diagnosticId"].is_null());
    assert!(
        me.diagnostics_handle("diagnostics.export", &json!({"id":id,"confirm":true}))
            .is_err()
    );
    assert_eq!(h.count("completeLogin"), 2);
}

#[test]
fn diagnostic_login_success_is_visible_only_to_the_verified_account() {
    let (_dir, _h, mut me) = fixture();
    login(&mut me);
    let own = call(&mut me, "diagnostics.list", json!({}));
    let record = &own["records"][0];
    assert_eq!(record["warn"], false);
    assert!(s(&record["summary"]).contains("已验证 DPoP"));
    assert!(s(&record["summary"]).contains("已核对"));
    let key = me.active_key().unwrap();
    me.set("activeKey", &json!("someone-else")).unwrap();
    assert_eq!(
        me.diagnostics_handle("diagnostics.list", &json!({}))
            .unwrap()["records"],
        json!([])
    );
    assert!(
        me.diagnostics_handle(
            "diagnostics.export",
            &json!({"id":record["id"],"confirm":true})
        )
        .is_err()
    );
    assert!(
        me.diagnostics_handle(
            "diagnostics.clear",
            &json!({"version":own["version"],"confirm":true})
        )
        .is_err()
    );
    me.set("activeKey", &json!(key)).unwrap();
    call(&mut me, "connection.disconnect", json!({}));
    me.diagnostic_end(
        crate::diagnostics::Trace::new(Operation::ManageMemory, Stage::Save, me.now()),
        Code::Ok,
    );
    assert_eq!(
        call(&mut me, "diagnostics.list", json!({}))["records"],
        json!([])
    );
    call(
        &mut me,
        "data.eraseAll",
        json!({"confirm":"ERASE_ALL_LOCAL_DATA"}),
    );
    assert!(
        !me.db
            .exists("SELECT 1 FROM settings WHERE key GLOB 'diagnostics.*'", [])
            .unwrap()
    );
}

#[test]
fn dpop_bearer_issued_after_consent_does_not_trigger_a_local_login_check() {
    let (_dir, h, mut me) = fixture();
    prepare(&mut me);
    me.connection_tick().unwrap();
    h.ops.lock().unwrap().clear();
    h.respond(
        "completeLogin",
        Ok(json!({"ok":false,"kind":"auth","subtype":"dpop_required","reason":"bearer_issued"})),
    );
    call(&mut me, "connection.complete", json!({}));
    me.connection_tick().unwrap();
    let view = me.connection_view(false);
    assert_eq!(view["dpopFailure"], "issuance");
    assert!(s(&view["reason"]).contains("Bearer"));
    assert!(!s(&view["reason"]).contains("重新授权"));
    assert_eq!(view["identityState"], "unverified");
    assert_eq!(view["readReady"], false);
    assert!(view.get("authorizationApp").is_none());
    assert_eq!(*h.ops.lock().unwrap(), ["completeLogin"]);
}
#[test]
fn dpop_fresh_login_rechecks_only_local_status_once_and_pins_the_returned_identity() {
    for kind in ["ready", "still_bearer", "other_user", "other_app"] {
        let (_dir, h, mut me) = fixture();
        prepare(&mut me);
        me.connection_tick().unwrap();
        h.ops.lock().unwrap().clear();
        let mut old = status();
        old["data"]["tokenType"] = json!("Bearer");
        h.respond("authStatus", Ok(old.clone()));
        let mut next = status();
        match kind {
            "still_bearer" => next = old,
            "other_user" => next["data"]["userOpenId"] = json!("ou_different"),
            "other_app" => next["data"]["appId"] = json!("cli_other"),
            _ => (),
        }
        h.respond("authStatus", Ok(next));
        call(&mut me, "connection.complete", json!({}));
        me.connection_tick().unwrap();
        assert_eq!(h.count("completeLogin"), 1);
        assert_eq!(h.count("authStatus"), 2);
        assert_eq!(h.count("beginLogin"), 0);
        assert!(!me.verified_connection());
        if kind == "ready" {
            assert_eq!(h.count("userInfo"), 1);
            assert_eq!(me.connection["identityState"], "awaiting_confirmation");
            assert_eq!(me.connection["refresh"]["tokenType"], "DPoP");
        } else {
            assert_eq!(h.count("userInfo"), 0);
            assert_ne!(me.connection["identityState"], "awaiting_confirmation");
            assert!(
                me.connection_handle("connection.confirmIdentity", &json!({}))
                    .is_err()
            );
            if kind == "still_bearer" {
                assert_eq!(me.connection_view(false)["dpopFailure"], "readback");
                let history = call(&mut me, "diagnostics.list", json!({}));
                let entry = &history["records"][0];
                assert_eq!(entry["code"], "dpop_readback");
                assert!(s(&entry["summary"]).contains("再次读取本机登录"));
                assert!(!entry.to_string().contains("bearer_issued"));
            }
        }
    }
}
#[test]
fn background_login_loss_records_the_failing_stage_and_keeps_restore_available() {
    for (stage, label) in [
        ("authStatus", "读取本机登录"),
        ("userInfo", "核对本人身份"),
        ("refresh", "检查续期结果"),
    ] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        if stage == "refresh" {
            let mut stale = status();
            stale["data"]["status"] = json!("needs_refresh");
            h.respond("authStatus", Ok(stale.clone()));
            h.respond("authStatus", Ok(stale));
        } else {
            h.respond(
                stage,
                Ok(json!({"ok":false,"kind":"auth","message":SECRET,"status":SECRET})),
            );
        }
        assert_eq!(me.assert_current_binding().unwrap_err().kind, "auth");
        assert_eq!(me.connection["identityState"], "unverified");
        assert_eq!(me.connection["oauthState"], "complete");
        let history = call(&mut me, "diagnostics.list", json!({}));
        let entry = &history["records"][0];
        assert_eq!(entry["code"], "auth");
        assert!(s(&entry["summary"]).contains(label), "{entry}");
        assert!(!history.to_string().contains(SECRET));
        call(&mut me, "connection.start", json!({"mode":"restore"}));
        assert!(me.verified_connection());
        assert!(me.connection["reason"].is_null());
    }
}

#[test]
fn dpop_incomplete_local_metadata_never_reaches_user_info_and_recovery_is_explicit() {
    for (field, value, reason, recheck) in [
        ("tokenType", json!("Bearer"), "未绑定 DPoP", false),
        ("tokenType", V::Null, "未返回完整", true),
        ("dpopKeyStatus", json!("missing"), "密钥", true),
        ("dpopKeyProvider", V::Null, "未返回完整", true),
        ("dpopKeyProvider", json!("wrong-store"), "保护级别", false),
        ("dpopKeySecurityLevel", json!("L2"), "保护级别", false),
    ] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        let key = me.active_key().unwrap();
        let mut bad = status();
        bad["data"][field] = value;
        h.respond("authStatus", Ok(bad));
        h.ops.lock().unwrap().clear();
        assert_eq!(me.assert_current_binding().unwrap_err().kind, "auth");
        assert!(!me.verified_connection());
        let view = me.connection_view(false);
        assert_eq!(view["oauthState"], "needs_authorization");
        assert!(s(&view["reason"]).contains(reason), "{view}");
        assert_eq!(yes(&view["canRecheckDpop"]), recheck);
        assert!(!me.connection_busy());
        assert!(me.require_identity().is_err());
        assert_eq!(me.active_key().unwrap(), key);
        assert_eq!(*h.ops.lock().unwrap(), ["authStatus"]);
        if recheck {
            call(&mut me, "connection.start", json!({"mode":"restore"}));
            assert!(me.verified_connection());
            assert!(me.connection["reason"].is_null());
            assert!(me.connection_view(false).get("canRecheckDpop").is_none());
            assert_eq!(
                *h.ops.lock().unwrap(),
                // A successful owner-initiated restore also checks the
                // existing local preparation record in finalize_config.
                ["authStatus", "authStatus", "userInfo", "get"]
            );
        }
    }
}
#[test]
fn dpop_diagnostics_separate_clock_binding_and_signature_without_secret_or_replay() {
    for (sub, expected, recheck) in [
        ("dpop_clock_sync_failed", "签名时间", true),
        ("dpop_key_missing", "密钥", true),
        ("dpop_binding_mismatch", "不匹配", false),
        ("dpop_proof_failed", "生成 DPoP 签名", true),
        ("dpop_token_rejected", "拒绝", true),
        ("dpop_new_sensitive_problem", "未通过", false),
    ] {
        let (_dir, h, mut me) = fixture();
        login(&mut me);
        h.ops.lock().unwrap().clear();
        h.respond(
            "userInfo",
            Ok(json!({"ok":false,"kind":"auth","subtype":sub,"message":SECRET,"hint":SECRET})),
        );
        let err = me.assert_current_binding().unwrap_err();
        assert!(err.message.contains(expected), "{err:?}");
        let view = me.connection_view(false);
        assert_eq!(view["readReady"], false);
        assert_eq!(yes(&view["canRecheckDpop"]), recheck);
        assert!(!view.to_string().contains(sub));
        assert!(!view.to_string().contains(SECRET));
        assert!(!me.verified_connection());
        assert!(me.assert_current_binding().is_err());
        assert_eq!(*h.ops.lock().unwrap(), ["authStatus", "userInfo"]);
    }
}
#[test]
fn dpop_failed_after_refresh_is_not_published_and_late_errors_do_not_lose_write_uncertainty() {
    let (_dir, h, mut me) = fixture();
    login(&mut me);
    let before = me.connection["refresh"].clone();
    let mut stale = status();
    stale["data"]["status"] = json!("needs_refresh");
    let mut fresh = status();
    fresh["data"]["dpopKeyStatus"] = json!("missing");
    fresh["data"]["expiresAt"] = json!("not-verified");
    h.respond("authStatus", Ok(stale));
    h.respond("authStatus", Ok(fresh));
    assert!(me.assert_current_binding().is_err());
    assert!(!me.verified_connection());
    assert_eq!(me.connection["refresh"], before);
    call(&mut me, "connection.start", json!({"mode":"restore"}));
    h.ops.lock().unwrap().clear();
    let error =
        json!({"kind":"auth","ok":false,"subtype":"dpop_proof_failed","resultUnknown":true});
    h.respond("sendText", Ok(error.clone()));
    assert_eq!(me.feishu("sendText", &json!({})).unwrap(), error);
    assert!(!me.verified_connection());
    assert_eq!(*h.ops.lock().unwrap(), ["sendText"]);
}
#[test]
fn identity_refresh_scope_rules_and_switch_revoke_prior_permissions() {
    let (_dir, h, mut me) = fixture();
    login(&mut me);
    h.ops.lock().unwrap().clear();
    let mut stale = status();
    stale["data"]["status"] = json!("needs_refresh");
    h.respond("authStatus", Ok(stale));
    let mut fresh = status();
    fresh["data"]["expiresAt"] = json!("2026-12-22T17:00:00+08:00");
    fresh["data"]["refreshExpiresAt"] = json!("2027-01-21T17:00:00+08:00");
    h.respond("authStatus", Ok(fresh.clone()));
    me.assert_current_binding().unwrap();
    assert_eq!(
        me.connection["refresh"]["accessExpiresAt"],
        fresh["data"]["expiresAt"]
    );
    assert_eq!(
        me.connection["refresh"]["expiresAt"],
        fresh["data"]["refreshExpiresAt"]
    );
    assert_eq!(
        *h.ops.lock().unwrap(),
        ["authStatus", "userInfo", "authStatus"]
    );
    let scopes = tool_scopes(
        &json!(["calendar:calendar:readonly", "unknown"]),
        &json!(["calendar_read", "calendar_create", "calendar_invite"]),
    )
    .unwrap();
    assert!(!scopes.contains(&"unknown".to_string()));
    assert!(!scopes.contains(&"calendar:calendar.event:read".to_string()));
    assert!(scopes.contains(&"calendar:calendar.event:create".to_string()));
    assert!(scopes.contains(&"calendar:calendar.event:update".to_string()));
    assert!(tool_scopes(&json!([]), &json!(["reply", "reply"])).is_err());
    let cloud = tool_scopes(
        &json!([]),
        &json!([
            "documents",
            "wiki_nodes",
            "document_media",
            "legacy_docs",
            "spreadsheets",
            "bases",
            "cloud_files",
            "presentations",
            "presentation_images"
        ]),
    )
    .unwrap();
    assert_eq!(
        cloud
            .iter()
            .filter(|v| v.as_str() == "docs:permission.member:auth")
            .count(),
        1
    );
    assert!(cloud.iter().all(|v| !v.starts_with("calendar:")
        && v != "im:message.send_as_user"
        && v != "drive:drive"));
    assert!(cloud.iter().any(|v| v == "drive:file:download"));
    h.respond(
        "userInfo",
        Ok(success(json!({"userOpenId":OWNER,"tenantId":"other"}))),
    );
    assert_eq!(me.assert_current_binding().unwrap_err().kind, "auth");
    assert_eq!(me.connection["identityState"], "mismatch");
}

fn tool_context(me: &mut Service, name: &str, args: &V) -> V {
    login(me);
    me.paused = false;
    me.model = json!({"ready":true,"fingerprint":"model_fixture"});
    me.aset("enabled", &json!(true)).unwrap();
    let key = me.active_key().unwrap();
    let chat = json!({"chatId":"oc_fixture","chatMode":"p2p","chatType":"p2p","p2pTargetType":"user","p2pTargetId":"ou_fixture_peer"});
    me.db
        .execute(
            "INSERT INTO discovered VALUES (?,'oc_fixture',?)",
            params![key, chat.to_string()],
        )
        .unwrap();
    let grant = json!({"grantId":"grant","scope":"global","automatic":true,"expiresAtMs":null,"maxWindowsPerChat":null});
    me.db
        .execute(
            "INSERT INTO grants VALUES ('grant',?,?,'allowed')",
            params![key, grant.to_string()],
        )
        .unwrap();
    let policy = json!({"accountKey":key,"chatId":"oc_fixture","policyId":"policy","version":1,"chatRevision":0,"enabled":true,"source":"owner_gui","modelConsent":true,"modelFingerprint":"model_fixture","readGrantId":"grant","expiresAtMs":NOW+60000,"documentIds":[DOC],"disclosureDocumentIds":[DOC],"documentSources":{(DOC):WIKI},"calendarId":CAL,"attendeeIds":["ou_fixture_peer"],"actions":["search_documents","reply","calendar_read","calendar_create","calendar_invite"]});
    me.db
        .execute(
            "INSERT INTO agent_policies VALUES (?,'oc_fixture','policy',?)",
            params![key, policy.to_string()],
        )
        .unwrap();
    let task = json!({"accountKey":key,"taskId":"task","chatId":"oc_fixture","status":"running","businessKey":"work","informationVersion":1,"source":{"type":"owner_gui","messageIds":[]}});
    me.save_task(&task).unwrap();
    let ctx =
        json!({"task":task,"policy":policy,"operationId":"op","toolName":name,"arguments":args});
    insert_operation(me, &ctx);
    ctx
}
fn insert_operation(me: &Service, ctx: &V) {
    let key = me.active_key().unwrap();
    let id = s(&ctx["operationId"]);
    let name = s(&ctx["toolName"]);
    let args = &ctx["arguments"];
    let hash = digest(&json!({"toolName":name,"arguments":args}));
    me.db.execute("INSERT INTO agent_operations VALUES (?1,'task',?2,'oc_fixture',?1,?3,?4,?5,'executing',NULL,'policy',1,?6,?6)",params![id,key,name,hash,args.to_string(),NOW]).unwrap();
}
#[test]
fn wiki_requires_two_grants_and_exact_source_and_records_access_only_after_success() {
    for bad in [
        "http://fixture.feishu.cn/wiki/wikiNodeFixture01",
        "https://fixture.feishu.cn.evil.example/wiki/wikiNodeFixture01",
        "https://user:pass@fixture.feishu.cn/wiki/wikiNodeFixture01",
        "https://fixture.feishu.cn:8443/wiki/wikiNodeFixture01",
        "https://FIXTURE.feishu.cn/wiki/wikiNodeFixture01",
        "https://fixture.feishu.cn/wiki/wikiNodeFixture01?q=secret",
        "https://fixture.feishu.cn/wiki/wikiNodeFixture01#test",
        "https://fixture.feishu.cn/wiki/wikiNodeFixture01/",
        "https://fixture.feishu.cn/wiki/short",
    ] {
        assert!(wiki_source_node(bad).is_none());
    }
    let (_dir, h, mut me) = fixture();
    let args = json!({"documentId":DOC});
    let ctx = tool_context(&mut me, "documents_read", &args);
    me.connection["scopeGranted"] = json!(["docx:document:readonly"]);
    assert!(me.external_tool("documents_read", &args, &ctx).is_err());
    assert_eq!(h.count("resolveWiki"), 0);
    me.connection["scopeGranted"] = scopes();
    h.respond("resolveWiki",Ok(success(json!({"documentId":"drifted_doc","nodeToken":"wikiNodeFixture01","sourceType":"wiki","sourceUrl":WIKI,"title":"合成资料"}))));
    assert_eq!(
        me.external_tool("documents_read", &args, &ctx).unwrap()["kind"],
        "permission"
    );
    assert_eq!(h.count("documentMeta"), 0);
    *h.cancel_after.lock().unwrap() = "documentMeta".into();
    assert!(me.external_tool("documents_read", &args, &ctx).is_err());
    assert_eq!(h.count("documentBody"), 0);
    assert!(
        !me.db
            .exists("SELECT 1 FROM agent_document_access", [])
            .unwrap()
    );
    h.cancelled.store(false, SeqCst);
    h.cancel_after.lock().unwrap().clear();
    let r = me.external_tool("documents_read", &args, &ctx).unwrap();
    assert_eq!(r["evidence"]["sourceUrl"], WIKI);
    assert_eq!(r["data"]["documentId"], DOC);
    let hash: String = me
        .db
        .query_row("SELECT content_sha FROM agent_document_access", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(hash, sha256(r["data"]["text"].to_string()));
    let search = json!({"query":"合成 节奏","documentIds":[DOC]});
    let ctx = merged(
        ctx,
        &json!({"toolName":"documents_search","arguments":search}),
    );
    let r = me.external_tool("documents_search", &search, &ctx).unwrap();
    assert_eq!(r["data"]["items"][0]["score"], 2);
    assert_eq!(r["evidence"]["sourceUrls"][0], WIKI);
    me.cleanup_tools(false).unwrap();
    assert!(
        !me.db
            .exists("SELECT 1 FROM agent_document_access", [])
            .unwrap()
    );
}
#[test]
fn calendar_deduplicates_business_input_and_redacted_verification_is_read_only() {
    let (_dir, h, mut me) = fixture();
    let args = event_args();
    let mut ctx = tool_context(&mut me, "calendar_create", &args);
    let r = me.external_tool("calendar_create", &args, &ctx).unwrap();
    assert_eq!(r["status"], "verified", "{r:?}");
    assert_eq!(r["data"]["invitationsAcceptedByParticipants"], false);
    ctx["operationId"] = json!("op2");
    insert_operation(&me, &ctx);
    let r = me.external_tool("calendar_create", &args, &ctx).unwrap();
    assert_eq!(r["status"], "verified");
    assert_eq!(r["data"]["operationId"], "op");
    assert_eq!(h.count("createEvent"), 1);
    assert_eq!(h.count("inviteAttendees"), 1);
    me.cleanup_tools(false).unwrap();
    let redacted: String = me
        .db
        .query_row(
            "SELECT params_json FROM agent_calendar_operations",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!redacted.contains("Synthetic meeting"));
    ctx["toolName"] = json!("calendar_reconcile");
    let r = me
        .external_tool("calendar_reconcile", &json!({"operationId":"op"}), &ctx)
        .unwrap();
    assert_eq!(r["status"], "verified");
    assert!(r["data"].get("summary").is_none());
    assert_eq!(h.count("createEvent"), 1);
    assert_eq!(h.count("inviteAttendees"), 1);
}
#[test]
fn unknown_calendar_writes_never_replay_on_restart() {
    for name in ["createEvent", "inviteAttendees"] {
        let (_dir, h, mut me) = fixture();
        let args = event_args();
        let ctx = tool_context(&mut me, "calendar_create", &args);
        h.respond(
            name,
            Ok(json!({"ok":false,"kind":"network","resultUnknown":true})),
        );
        let r = me.external_tool("calendar_create", &args, &ctx).unwrap();
        assert_eq!(r["status"], "unknown");
        h.respond(
            "listAttendees",
            Ok(success(json!({"attendees":[],"hasMore":false}))),
        );
        me.tools_init().unwrap();
        let r = me.external_tool("calendar_create", &args, &ctx).unwrap();
        assert_eq!(r["status"], "unknown");
        assert_eq!(h.count(name), 1);
        assert_eq!(h.count("createEvent"), 1);
    }
    let (_dir, h, mut me) = fixture();
    let args = event_args();
    let ctx = tool_context(&mut me, "calendar_create", &args);
    *h.cancel_after.lock().unwrap() = "createEvent".into();
    assert!(me.external_tool("calendar_create", &args, &ctx).is_err());
    let row: (String, String, String) = me
        .db
        .query_row(
            "SELECT event_status,event_id,invite_status FROM agent_calendar_operations",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "accepted".to_owned(),
            "event_a".to_owned(),
            "not_started".to_owned()
        )
    );
    assert_eq!(h.count("inviteAttendees"), 0);
    me.db
        .execute(
            "UPDATE agent_calendar_operations SET invite_status='executing'",
            [],
        )
        .unwrap();
    me.tools_init().unwrap();
    assert!(me.db.exists("SELECT 1 FROM agent_calendar_operations WHERE event_status='accepted' AND invite_status='unknown'",[]).unwrap());
}
#[test]
fn busy_shared_calendar_and_mismatched_event_prevent_invites() {
    for case in ["shared", "busy", "mismatch", "wrong_attendee", "cursor"] {
        let (_dir, h, mut me) = fixture();
        let args = event_args();
        let ctx = tool_context(&mut me, "calendar_create", &args);
        match case{
            "shared"=>h.respond("getCalendar",Ok(success(json!({"calendarId":CAL,"type":"shared","role":"owner"})))),
            "busy"=>h.respond("freeBusy",Ok(success(json!({"userId":OWNER,"busy":[{"startTime":args["startTime"],"endTime":args["endTime"]}]})))),
            "mismatch"=>{let mut bad=event();bad["data"]["timeZone"]=json!("UTC");h.respond("getEvent",Ok(bad));}
            "wrong_attendee"=>h.respond("listAttendees",Ok(success(json!({"attendees":[{"userId":"ou_extra"}],"hasMore":false})))),
            _=>{for _ in 0..2{h.respond("listAttendees",Ok(success(json!({"attendees":[],"hasMore":true,"nextPageToken":"same"}))));}}
        }
        let r = me.external_tool("calendar_create", &args, &ctx).unwrap();
        assert_eq!(r["ok"], false);
        if matches!(case, "shared" | "busy") {
            assert_eq!(r["notDispatched"], true);
            assert_eq!(h.count("createEvent"), 0);
        } else {
            assert_eq!(r["status"], "unknown");
        }
        if case == "shared" {
            assert_eq!(h.count("freeBusy"), 0);
        }
        if matches!(case, "shared" | "busy" | "mismatch") {
            assert_eq!(h.count("inviteAttendees"), 0);
        }
    }
}

#[test]
fn update_waits_for_automatic_identity_restore_without_starting_new_work() {
    let (dir, host, mut me) = fixture();
    login(&mut me);
    drop(me);
    host.ops.lock().unwrap().clear();
    let mut me = Service::open(&dir.0, host.clone()).unwrap();
    call(&mut me, "runtime.startup", json!({}));
    assert!(me.restoring_connection());
    let prepare =
        json!({"requestId":"native-restore","method":"runtime.prepareUpdate","params":{}});
    assert_eq!(me.handle(&prepare, true)["data"]["ready"], false);
    me.tick().unwrap();
    assert!(me.verified_connection());
    assert_eq!(me.handle(&prepare, true)["data"]["ready"], true);
    me.tick().unwrap();
    assert_eq!(*host.ops.lock().unwrap(), ["authStatus", "userInfo"]);
}

#[test]
fn waiting_browser_allows_reads_blocks_updates_and_cancellation_discards_late_login() {
    let (_dir, _host, mut me) = fixture();
    login(&mut me);
    me.start_session().unwrap();
    let released = Arc::new(AtomicBool::new(false));
    struct Flag(Arc<AtomicBool>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, SeqCst)
        }
    }
    let flag = Flag(released.clone());
    let poll: LoginWait = Box::new(move || {
        let _guard = &flag;
        Ok(None)
    });
    me.await_authorization(false, poll).unwrap();
    assert_eq!(
        me.snapshot().unwrap()["connection"]["oauthState"],
        "polling"
    );
    assert_eq!(
        me.handle(
            &json!({"requestId":"update","method":"runtime.prepareUpdate","params":{}}),
            true
        )["error"]["kind"],
        "conflict"
    );
    call(&mut me, "connection.cancel", json!({}));
    assert!(released.load(SeqCst));
    me.connection_tick().unwrap();
    assert_eq!(me.connection["oauthState"], "cancelled");
    assert!(!me.verified_connection());
}
