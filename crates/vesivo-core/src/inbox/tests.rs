use super::*;
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst},
    },
};
const BASE: i64 = 1_795_400_000_000;
const CHAT: &str = "oc_fixture_group";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local")
            .join(format!("inbox-test-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&root)
            .unwrap();
        Self(root.canonicalize().unwrap())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn oracle() -> V {
    parse(include_str!("tests/oracle.json")).unwrap()
}
fn ok(data: V) -> V {
    json!({"ok":true,"kind":"success","identity":"user","data":data})
}
fn page(messages: V) -> V {
    ok(json!({"items":messages,"hasMore":false,"nextPageToken":null}))
}
#[derive(Default)]
struct Mock {
    at: AtomicI64,
    seq: AtomicU64,
    cancelled: AtomicBool,
    methods: Mutex<Vec<V>>,
    pages: Mutex<VecDeque<V>>,
    directory: Mutex<V>,
    mute: Mutex<V>,
    status: Mutex<V>,
    reads: Mutex<VecDeque<V>>,
    cancel_on_page: AtomicBool,
    advance_on_page: AtomicI64,
}
impl Mock {
    fn fixture() -> Arc<Self> {
        let host = Self::default();
        host.at.store(BASE, SeqCst);
        *host.directory.lock().unwrap() =
            ok(json!({"items":oracle()["directory"],"hasMore":true,"nextPageToken":"fixture-2"}));
        *host.mute.lock().unwrap() = ok(json!({}));
        *host.status.lock().unwrap() = ok(
            json!({"tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3",
            "userOpenId":"ou_fixture_owner","appId":"cli_fixture","status":"ready","brand":"feishu","scopes":feishu::READ_SCOPES}),
        );
        Arc::new(host)
    }
    fn push(&self, v: V) {
        self.pages.lock().unwrap().push_back(v);
    }
    fn calls(&self, name: &str) -> Vec<V> {
        self.methods
            .lock()
            .unwrap()
            .iter()
            .filter(|v| v["name"] == name)
            .map(|v| v["params"].clone())
            .collect()
    }
    fn advance(&self, ms: i64) {
        self.at.fetch_add(ms, SeqCst);
    }
}
impl Host for Mock {
    fn now(&self) -> i64 {
        self.at.load(SeqCst)
    }
    fn id(&self) -> String {
        format!(
            "00000000-0000-4000-8000-{:012x}",
            self.seq.fetch_add(1, SeqCst)
        )
    }
    fn profile_ready(&self) -> bool {
        true
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(SeqCst)
    }
    fn emit(&self, event: V) {
        assert_eq!(event["event"], "state");
    }
    fn call(&self, kind: &str, params: V) -> Result<V> {
        assert_eq!(
            kind, "cli",
            "no model or credential operation in inbox fixtures"
        );
        self.methods.lock().unwrap().push(params.clone());
        Ok(match s(&params["name"]) {
            "authStatus" => self.status.lock().unwrap().clone(),
            "userInfo" => ok(json!({"userOpenId":"ou_fixture_owner","tenantId":"tenant_fixture"})),
            "listChats" => self.directory.lock().unwrap().clone(),
            "groupMuteStatus" => self.mute.lock().unwrap().clone(),
            "listMessages" => {
                if self.cancel_on_page.load(SeqCst) {
                    self.cancelled.store(true, SeqCst);
                }
                self.advance(self.advance_on_page.load(SeqCst));
                self.pages
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("unexpected read")
            }
            "getMessage" => self
                .reads
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected readback"),
            method => panic!("forbidden platform action {method}"),
        })
    }
}
fn request(service: &mut Service, method: &str, p: V) -> V {
    let r = json!({"requestId":service.id(),"method":method,"params":p,"expectedRevision":service.revision().unwrap()});
    service.handle(&r, method.starts_with("runtime."))
}
fn call(service: &mut Service, method: &str, p: V) -> V {
    let r = request(service, method, p);
    assert_eq!(r["ok"], true, "{method}: {}", r["error"]);
    r["data"].clone()
}
mod accounts;
fn connected(root: &Scratch, host: &Arc<Mock>) -> Service {
    let path = root.0.join("external/v1/feishu/config");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&path)
        .unwrap();
    let config = path.join("config.json");
    fs::write(
        &config,
        json!({"apps":[{"name":"vesivo","appId":"cli_fixture","dpopMode":"required"}]}).to_string(),
    )
    .unwrap();
    fs::set_permissions(config, fs::Permissions::from_mode(0o600)).unwrap();
    let mut service = Service::open(&root.0, host.clone()).unwrap();
    call(
        &mut service,
        "connection.prepare",
        json!({"acceptIndependentStorage":true}),
    );
    call(&mut service, "connection.start", json!({"mode":"restore"}));
    service.connection_tick().unwrap();
    call(&mut service, "connection.confirmIdentity", json!({}));
    call(&mut service, "runtime.pause", json!({"paused":false}));
    assert!(service.verified_connection());
    service
}
fn discover(service: &mut Service) -> V {
    call(
        service,
        "chats.discover",
        json!({"chatType":"all","recent":true}),
    )["page"]
        .clone()
}
fn manual(service: &mut Service) -> String {
    discover(service);
    s(&call(service, "reading.grant", oracle()["grant"].clone())["readGrants"][0]["grantId"])
        .to_owned()
}
fn run(service: &mut Service, id: &str) -> V {
    request(service, "reading.run", json!({"grantId":id,"chatId":CHAT}))
}
fn peer(id: &str, delta: i64) -> V {
    json!({"messageId":id,"chatId":CHAT,"msgType":"text","text":"隔离测试","createTimeMs":BASE+delta,"sender":{"type":"user","id":"ou_other"}})
}

#[test]
fn frozen_js_and_rust_match_directory_paging_messages_ledger_and_deletion() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let trace = oracle();
    assert_eq!(discover(&mut service), trace["page"]);
    let id =
        s(&call(&mut service, "reading.grant", trace["grant"].clone())["readGrants"][0]["grantId"])
            .to_owned();
    let mut expected = Vec::new();
    for p in items(&trace["pages"]) {
        h.push(p["result"].clone());
        expected.push(p["request"].clone());
    }
    assert_eq!(run(&mut service, &id)["ok"], true);
    assert_eq!(
        service.message_page(&json!({"chatId":CHAT})).unwrap(),
        trace["initial"]
    );
    for dt in [2000, 1000] {
        h.advance(dt);
        assert_eq!(run(&mut service, &id)["ok"], true);
    }
    assert_eq!(h.calls("listMessages"), expected);
    assert_eq!(
        service.list_messages(CHAT, None).unwrap(),
        items(&trace["raw"])
    );
    assert_eq!(
        service
            .list_messages(CHAT, Some(&json!(["om_self"])))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(&mut service, "data.messages", json!({"chatId":CHAT})),
        trace["messages"]
    );
    let snapshot = service.snapshot().unwrap();
    let mut chat = items(&snapshot["chats"])
        .iter()
        .find(|v| v["chatId"] == CHAT)
        .unwrap()
        .clone();
    assert!(uuid::Uuid::parse_str(s(&chat["activity"]["id"])).is_ok());
    chat["activity"].as_object_mut().unwrap().remove("id");
    // The frozen JS baseline predates the local unread counter.
    assert_eq!(
        chat["activity"]
            .as_object_mut()
            .unwrap()
            .remove("unreadCount"),
        Some(json!(2))
    );
    assert_eq!(chat, trace["chat"]);
    assert_eq!(snapshot["readGrants"][0]["usage"], trace["usage"]);
    assert_eq!(snapshot["data"]["traffic"]["activeWeek"], 1);
    assert_eq!(snapshot["data"]["traffic"]["days"][6]["group"], 2);
    assert_eq!(snapshot["data"]["traffic"]["days"][6]["mentions"], 1);
    let store = service.current_store().unwrap();
    assert_eq!(store.chat(CHAT).unwrap().unwrap(), trace["cursor"]);
    let runs = store
        .db
        .prepare("SELECT summary_json FROM sync_runs ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|r| parse(&r.unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(runs, items(&trace["runs"]));
    assert_eq!(run(&mut service, &id)["error"]["kind"], "permission");
    assert_eq!(h.calls("listMessages"), expected);
    call(&mut service, "data.deleteBodies", json!({}));
    assert_eq!(
        call(&mut service, "data.messages", json!({"chatId":CHAT})),
        trace["deleted"]
    );
    let data = service.data_counts().unwrap();
    assert_eq!(data["bodyCount"], 0);
    assert_eq!(data["traffic"]["activeWeek"], 0);
    assert!(service.paused);
}

#[test]
fn unread_counts_only_fresh_peers_and_acknowledges_exact_activity_across_restarts() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let id = manual(&mut service);
    let activity = |v: &Service| {
        v.chats()
            .unwrap()
            .into_iter()
            .find(|c| c["chatId"] == CHAT)
            .unwrap()["activity"]
            .clone()
    };
    h.push(page(json!([peer("om_history", -1000)])));
    assert_eq!(run(&mut service, &id)["ok"], true);
    assert!(activity(&service).is_null());

    h.advance(1000);
    h.push(page(json!([
        peer("om_first", 500),
        peer("om_first", 500),
        merged(
            peer("om_self", 800),
            &json!({"sender":{"id":"ou_fixture_owner","type":"user"}})
        ),
        merged(peer("om_system", 700), &json!({"msgType":"system"})),
        merged(peer("om_gone", 600), &json!({"deleted":true})),
        merged(peer("om_erased", 400), &json!({"bodyDeleted":true}))
    ])));
    assert_eq!(run(&mut service, &id)["ok"], true);
    let first = activity(&service);
    assert_eq!(first["unreadCount"], 1);
    discover(&mut service);
    call(&mut service, "data.messages", json!({"chatId":CHAT}));
    assert_eq!(activity(&service), first);

    h.advance(1000);
    h.push(page(json!([
        peer("om_first", 500),
        peer("om_second", 500),
        peer("om_late", 300)
    ])));
    assert_eq!(run(&mut service, &id)["ok"], true);
    let latest = activity(&service);
    assert_ne!(latest["id"], first["id"]);
    assert_eq!(latest["unreadCount"], 3);
    assert_eq!(latest["atMs"], BASE + 500);
    let ack = |a: &V| json!({"chatId":CHAT,"activityId":a["id"]});
    call(&mut service, "chats.markRead", ack(&first));
    assert_eq!(activity(&service), latest);
    drop(service);
    let mut service = Service::open(&root.0, h.clone()).unwrap();
    call(&mut service, "runtime.startup", json!({}));
    service.connection_tick().unwrap();
    assert!(service.verified_connection());
    assert_eq!(activity(&service), latest);
    let before = h.methods.lock().unwrap().len();
    call(&mut service, "chats.markRead", ack(&latest));
    call(&mut service, "chats.markRead", ack(&latest));
    assert_eq!(h.methods.lock().unwrap().len(), before);
    let read = merged(latest, &json!({"unreadCount":0}));
    assert_eq!(activity(&service), read);
    drop(service);
    let service = Service::open(&root.0, h).unwrap();
    assert_eq!(activity(&service), read);
}

#[test]
fn bounded_windows_fail_closed_without_committing_partial_pages() {
    for variant in [
        "permission",
        "duplicate",
        "bad_identity",
        "cross_chat",
        "invalid_sender",
        "too_many",
        "expired",
        "cancelled",
        "throttled",
        "retry_budget",
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut service = connected(&root, &h);
        let id = manual(&mut service);
        let first =
            ok(json!({"items":[peer("om_partial",-12000)],"hasMore":true,"nextPageToken":"next"}));
        h.push(first.clone());
        let last = match variant {
            "permission" => json!({"ok":false,"kind":"permission"}),
            "duplicate" => first,
            "bad_identity" => merged(page(json!([])), &json!({"identity":"bot"})),
            "cross_chat" => page(json!([merged(
                peer("om_cross", -1000),
                &json!({"chatId":"oc_other"})
            )])),
            "invalid_sender" => page(json!([merged(
                peer("om_null", -1000),
                &json!({"sender":{"id":null,"type":"user"}})
            )])),
            "too_many" => page(json!(vec![peer("om_over", -1000); 20])),
            "expired" => {
                h.advance_on_page.store(600001, SeqCst);
                page(json!([]))
            }
            "cancelled" => {
                h.cancel_on_page.store(true, SeqCst);
                page(json!([]))
            }
            "throttled" => json!({"ok":false,"kind":"rate_limit","retryAfterMs":60000}),
            "retry_budget" => {
                h.push(json!({"ok":false,"kind":"network"}));
                json!({"ok":false,"kind":"network"})
            }
            _ => unreachable!(),
        };
        h.push(last);
        let reply = run(&mut service, &id);
        assert_eq!(reply["ok"], false, "{variant}");
        let requests = match variant {
            "cancelled" | "expired" => 1,
            "retry_budget" => 3,
            _ => 2,
        };
        assert_eq!(h.calls("listMessages").len(), requests, "{variant}");
        let store = service.current_store().unwrap();
        assert!(store.messages(CHAT, None).unwrap().is_empty());
        assert_eq!(store.chat(CHAT).unwrap().unwrap()["checkpointSec"], V::Null);
        let grant = &service.grants().unwrap()[0];
        assert_eq!(grant["usage"][0]["windowsUsed"], 1);
        assert_eq!(grant["usage"][0]["requestsUsed"], requests);
    }
}

#[test]
fn automatic_collection_advances_past_recalled_text_without_unread_or_reply_eligibility() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    call(
        &mut service,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    );
    service.inbox_tick().unwrap();
    h.advance(2000);
    let mut recalled = peer("om_gone", 500);
    recalled["deleted"] = json!(true);
    recalled.as_object_mut().unwrap().remove("text");
    h.push(ok(
        json!({"items":[recalled],"hasMore":true,"nextPageToken":"next"}),
    ));
    h.push(page(json!([peer("om_live", 1000)])));
    service.inbox_tick().unwrap();
    let snap = service.snapshot().unwrap();
    assert!(snap["runtime"]["inbox"]["error"].is_null());
    assert_eq!(snap["runtime"]["inbox"]["lastReadMs"], BASE + 2000);
    assert_eq!(snap["chats"][0]["activity"]["unreadCount"], 1);
    let store = service.current_store().unwrap();
    assert_eq!(
        store.chat(CHAT).unwrap().unwrap()["checkpointSec"],
        BASE / 1000 + 2
    );
    let rows = service.list_messages(CHAT, None).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["messageId"], "om_gone");
    assert_eq!(rows[0]["eligibleForReply"], false);
    assert_eq!(rows[1]["eligibleForReply"], true);
}

#[test]
fn automatic_grant_survives_startup_and_rotates_without_a_webview() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    *h.mute.lock().unwrap() = ok(json!({CHAT:true}));
    let g = call(
        &mut service,
        "reading.inbox",
        json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
    )["readGrants"][0]
        .clone();
    let id = s(&g["grantId"]);
    assert!(continuous_inbox(&g));
    service.inbox_tick().unwrap();
    h.advance(2000);
    h.push(page(json!([
        peer("om_pre", -500),
        peer("om_exact", 0),
        peer("om_new", 120)
    ])));
    service.inbox_tick().unwrap();
    let snap = service.snapshot().unwrap();
    assert_eq!(snap["runtime"]["inbox"]["recentIds"], json!([CHAT]));
    assert_eq!(snap["runtime"]["inbox"]["lastReadMs"], BASE + 2000);
    assert_eq!(snap["chats"][0]["muted"], true);
    assert!(snap["chats"][0]["activity"]["preview"].is_null());
    assert_eq!(snap["data"]["messageCount"], 1);
    assert_eq!(
        service.list_messages(CHAT, None).unwrap()[0]["messageId"],
        "om_new"
    );
    let key = service.active_key().unwrap();
    let path = root.0.join("accounts").join(key).join("messages.sqlite");
    drop(service);
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA user_version=0").unwrap();
    drop(db);
    let calls = h.methods.lock().unwrap().len();
    let mut service = Service::open(&root.0, h.clone()).unwrap();
    assert_eq!(h.methods.lock().unwrap().len(), calls);
    assert!(!service.verified_connection());
    call(&mut service, "runtime.startup", json!({}));
    service.tick().unwrap();
    assert!(service.verified_connection());
    assert_eq!(
        service
            .current_store()
            .unwrap()
            .db
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(service.grants().unwrap()[0]["grantId"], id);
    assert_eq!(service.grants().unwrap()[0]["usage"][0]["windowsUsed"], 1);
    *h.mute.lock().unwrap() = json!({"ok":false,"kind":"network"});
    h.push(page(json!([peer("om_new", 120), peer("om_later", 2200)])));
    h.advance(31_000);
    service.tick().unwrap();
    assert_eq!(service.snapshot().unwrap()["chats"][0]["muted"], true);
    assert_eq!(service.list_messages(CHAT, None).unwrap().len(), 2);
    assert_eq!(h.calls("listMessages")[1]["startTimeSec"], BASE / 1000);
    call(
        &mut service,
        "reading.pause",
        json!({"grantId":id,"paused":true}),
    );
    h.advance(31_000);
    service.tick().unwrap();
    call(&mut service, "runtime.sleep", json!({}));
    h.advance(360_000);
    service.tick().unwrap();
    call(&mut service, "runtime.wake", json!({}));
    service.tick().unwrap();
    assert_eq!(h.calls("listMessages").len(), 2);
    call(
        &mut service,
        "reading.pause",
        json!({"grantId":id,"paused":false}),
    );
    call(&mut service, "reading.revoke", json!({"grantId":id}));
    service.tick().unwrap();
    h.advance(31_000);
    service.tick().unwrap();
    assert_eq!(h.calls("listMessages").len(), 2);
}

#[test]
fn automatic_grant_requires_explicit_continuation_and_old_chats_get_a_turn() {
    let valid =
        json!({"scope":"global","automatic":true,"expiresAtMs":null,"maxWindowsPerChat":null});
    for key in ["scope", "automatic", "expiresAtMs", "maxWindowsPerChat"] {
        let mut g = valid.clone();
        g.as_object_mut().unwrap().remove(key);
        assert!(!continuous_inbox(&g));
        assert_eq!(read_deadline(&g), 0);
        assert!(!has_read_window(&g, 0));
    }
    let mut monitor = Monitor::new("old");
    let chats=["a","b","c","d"].map(|id|json!({"chatId":id,"selected":true,"readMode":"inherit","decision":"allowed","paused":false}));
    for (index, expected) in ["d", "d", "a", "d", "d", "b"].iter().enumerate() {
        monitor.rank(&chats[3..]);
        let due = HashSet::from(["a", "b", "c", "d"]);
        assert_eq!(
            monitor.choose(&chats, &due).as_deref(),
            Some(*expected),
            "turn {index}"
        );
    }
}

#[test]
fn bad_binding_and_scope_loss_stop_before_reading() {
    for (key, value) in [
        ("appId", json!("cli_other")),
        ("scopes", json!([])),
        ("dpopKeyStatus", json!("missing")),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut service = connected(&root, &h);
        let id = manual(&mut service);
        h.status.lock().unwrap()["data"][key] = value;
        let r = run(&mut service, &id);
        assert_eq!(r["ok"], false);
        assert!(h.calls("listMessages").is_empty());
        let grant = &service.grants().unwrap()[0];
        assert_eq!(grant["usage"][0]["windowsUsed"], 1);
        assert_eq!(
            grant["decision"],
            if key == "appId" { "revoked" } else { "allowed" }
        );
    }
}

#[test]
fn expiry_allows_narrower_withdrawal_only_and_replacement_preserves_usage() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let id = manual(&mut service);
    h.push(page(json!([])));
    assert_eq!(run(&mut service, &id)["ok"], true);
    call(&mut service, "reading.grant", oracle()["grant"].clone());
    let grant = &service.grants().unwrap()[0];
    assert_ne!(grant["grantId"], id);
    assert_eq!(grant["usage"][0]["windowsUsed"], 1);
    let p = json!({"chatId":CHAT,"selected":true,"paused":false,"marker":true,"actions":{"read_context":true},"decision":"allowed","expiresAtMs":BASE+1000});
    call(&mut service, "chats.update", p.clone());
    h.advance(1000);
    for patch in [
        json!({}),
        json!({"decision":"revoked","expiresAtMs":BASE+1}),
        json!({"decision":"revoked","actions":{"reply":true}}),
    ] {
        assert_eq!(
            request(&mut service, "chats.update", merged(p.clone(), &patch))["error"]["kind"],
            "validation"
        );
    }
    call(
        &mut service,
        "chats.update",
        merged(
            p,
            &json!({"decision":"revoked","selected":false,"actions":{}}),
        ),
    );
    let grant = &service.grants().unwrap()[0];
    assert_eq!(grant["decision"], "revoked");
    assert_eq!(grant["usage"][0]["windowsUsed"], 1);
    assert_eq!(
        run(&mut service, s(&grant["grantId"]))["error"]["kind"],
        "permission"
    );
}

fn send_op(store: &Store, id: &str) -> V {
    let approval = json!({"approvalId":format!("authorization-{id}"),"approvedBy":"user","source":"user_config","identity":"user","maxUses":1,
        "chatId":CHAT,"accountKey":store.key,"text":"synthetic secret body","parentMessageId":"om_parent",
        "approvedAt":"2026-01-01T00:00:00Z","expiresAt":"2026-12-31T00:00:00Z"});
    json!({"operationId":id,"chatId":CHAT,"parentMessageId":"om_parent","text":approval["text"],"authorization":approval})
}

#[test]
fn one_use_approval_and_restart_preserve_uuid_without_retry() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let service = connected(&root, &h);
    let store = service.current_store().unwrap();
    store.select_chat(CHAT, "group", BASE / 1000).unwrap();
    let raw = send_op(store, "op1");
    assert!(send::authorized(&raw, &store.key, BASE, None));
    for patch in [
        json!({"maxUses":2}),
        json!({"identity":"bot"}),
        json!({"source":"chat_message"}),
        json!({"chatId":"oc_wrong"}),
        json!({"expiresAt":"2026-01-01T00:00:00Z"}),
        json!({"approvedAt":"2027-01-01T00:00:00Z"}),
        json!({"text":"modified"}),
    ] {
        let mut v = raw.clone();
        v["authorization"] = merged(v["authorization"].clone(), &patch);
        assert!(!send::authorized(&v, &store.key, BASE, None));
    }
    let op = store.prepare_send(&raw, &h.id(), BASE).unwrap();
    assert_eq!(store.prepare_send(&raw, &h.id(), BASE).unwrap(), op);
    assert!(
        store
            .prepare_send(
                &merged(raw.clone(), &json!({"text":"modified"})),
                &h.id(),
                BASE
            )
            .is_err()
    );
    assert!(
        store
            .prepare_send(
                &merged(raw, &json!({"operationId":"replay"})),
                &h.id(),
                BASE
            )
            .is_err()
    );
    let (command, args) = send::message_command(&op, true);
    assert_eq!(command, "replyText");
    assert_eq!(
        args,
        json!({"text":op["text"],"uuid":op["uuid"],"dryRun":true,"replyInThread":false,"messageId":"om_parent"})
    );
    store.claim_send(&op, BASE).unwrap();
    assert!(store.claim_send(&op, BASE).is_err());
    let key = store.key.clone();
    drop(service);
    let lock = root
        .0
        .join("accounts")
        .join(&key)
        .join("messages.sqlite.lock");
    fs::write(
        &lock,
        json!({"pid":std::process::id(),"token":"active"}).to_string(),
    )
    .unwrap();
    assert!(Service::open(&root.0, h.clone()).is_err());
    assert!(lock.exists());
    fs::write(&lock, json!({"pid":2147483647,"token":"stale"}).to_string()).unwrap();
    let mut service = Service::open(&root.0, h.clone()).unwrap();
    let store = service.current_store().unwrap();
    let recovered = store.operation("op1").unwrap().unwrap();
    assert_eq!(recovered["status"], "unknown");
    assert_eq!(recovered["uuid"], op["uuid"]);
    assert!(store.claim_send(&recovered, BASE).is_err());
    assert_eq!(
        service
            .verify_message(&recovered, Some(("om_reply", false)), false)
            .unwrap()["kind"],
        "unknown"
    );
    assert!(h.calls("getMessage").is_empty());
    call(&mut service, "runtime.startup", json!({}));
    service.tick().unwrap();
    let verified = json!({"messageId":"om_reply","chatId":CHAT,"sender":{"id":"ou_fixture_owner","type":"user"},"msgType":"text","text":op["text"],"parentId":"om_parent"});
    for patch in [
        json!({"chatId":"oc_another"}),
        json!({"sender":{"id":"ou_fixture_owner","type":"app"}}),
        json!({"deleted":true}),
        json!({"text":"different"}),
        json!({"parentId":"om_wrong"}),
    ] {
        h.reads
            .lock()
            .unwrap()
            .push_back(ok(json!({"message":merged(verified.clone(),&patch)})));
        assert_eq!(
            service
                .verify_message(&recovered, Some(("om_reply", true)), false)
                .unwrap()["kind"],
            "protocol"
        );
    }
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":verified})));
    assert_eq!(
        service
            .verify_message(&recovered, Some(("om_reply", true)), false)
            .unwrap()["status"],
        "verified"
    );
    assert_eq!(
        service
            .current_store()
            .unwrap()
            .classify(&verified)
            .unwrap(),
        "agent_echo"
    );
    assert_eq!(
        service
            .current_store()
            .unwrap()
            .classify(&merged(verified.clone(), &json!({"messageId":"om_manual"})))
            .unwrap(),
        "self_unattributed"
    );
    let visible = call(&mut service, "data.operations", json!({}));
    assert_eq!(visible["operations"][0]["uuid"], op["uuid"]);
    assert!(!visible.to_string().contains("synthetic secret body"));
    call(&mut service, "data.deleteBodies", json!({}));
    let scrubbed = service
        .current_store()
        .unwrap()
        .operation("op1")
        .unwrap()
        .unwrap();
    assert_eq!(scrubbed["lastResult"], V::Null);
    assert!(!scrubbed.to_string().contains("synthetic secret body"));
    assert_eq!(
        service
            .current_store()
            .unwrap()
            .classify(&verified)
            .unwrap(),
        "agent_echo"
    );
}

#[test]
fn receipt_allowlist_and_known_rejections_are_durable() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let store = service.current_store().unwrap();
    store.select_chat(CHAT, "group", BASE / 1000).unwrap();
    for (r, expected, receipt) in [
        (json!({"ok":false,"kind":"network"}), "unknown", V::Null),
        (
            json!({"ok":false,"kind":"protocol","platformMessageId":"om_$unsafe"}),
            "unknown",
            V::Null,
        ),
        (
            json!({"ok":false,"kind":"protocol","platformMessageId":"om_partial"}),
            "unknown",
            json!("om_partial"),
        ),
        (json!({"ok":false,"kind":"permission"}), "rejected", V::Null),
        (json!({"ok":false,"kind":"auth"}), "rejected", V::Null),
        (json!({"ok":false,"kind":"business"}), "rejected", V::Null),
        (json!({"ok":false,"kind":"rate_limit"}), "rejected", V::Null),
        (ok(json!({})), "unknown", V::Null),
        (
            ok(json!({"message":{"messageId":"om_ok"}})),
            "accepted",
            json!("om_ok"),
        ),
    ] {
        let op = store
            .prepare_send(&send_op(store, &h.id()), &h.id(), BASE)
            .unwrap();
        store.claim_send(&op, BASE).unwrap();
        let saved = store.send_receipt(&op, &r, BASE).unwrap();
        assert_eq!(saved["status"], expected);
        assert_eq!(saved["platformMessageId"], receipt);
        assert!(store.claim_send(&op, BASE).is_err());
    }
    let key = store.key.clone();
    let path = root.0.join("accounts").join(key).join("messages.sqlite");
    call(
        &mut service,
        "data.clearConfiguration",
        json!({"confirm":"CLEAR_LOCAL_CONFIGURATION"}),
    );
    assert!(path.exists());
    let registration = json!({"reference":"retained"});
    service.set("takeover.v1", &registration).unwrap();
    let id = h.id();
    let erase = json!({"method":"data.eraseAll","params":{"confirm":"ERASE_ALL_LOCAL_DATA"},"requestId":id,"expectedRevision":service.revision().unwrap()});
    assert_eq!(service.handle(&erase, false)["ok"], true);
    assert_eq!(service.get("takeover.v1", V::Null).unwrap(), registration);
    assert!(!path.exists());
    call(
        &mut service,
        "preferences.save",
        json!({"appearance":"dark","defaultMarker":true}),
    );
    assert_eq!(service.handle(&erase, false)["duplicate"], true);
    assert_eq!(service.preferences["appearance"], "dark");
    assert!(service.inbox.stores.is_empty());
}

#[test]
fn insert_failure_rolls_back_every_message_and_checkpoint() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let service = connected(&root, &h);
    let store = service.current_store().unwrap();
    let chat = store.select_chat(CHAT, "group", BASE / 1000 - 60).unwrap();
    store.db.execute_batch("CREATE TRIGGER reject_second BEFORE INSERT ON messages WHEN new.message_id='om_b' BEGIN SELECT RAISE(ABORT,'fixture');END;").unwrap();
    assert!(
        store
            .commit_window(
                CHAT,
                &[peer("om_a", -1000), peer("om_b", -500)],
                BASE / 1000,
                true,
                &mut json!({}),
                BASE
            )
            .is_err()
    );
    assert_eq!(store.chat(CHAT).unwrap().unwrap(), chat);
    assert!(store.messages(CHAT, None).unwrap().is_empty());
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM sync_runs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}
