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
        platform::create_private_dir_all(&root).unwrap();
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
    #[cfg(windows)]
    root: Mutex<PathBuf>,
    #[cfg(windows)]
    service_lost_before_cleanup: AtomicBool,
    #[cfg(windows)]
    service_lost_during_cleanup: AtomicBool,
    at: AtomicI64,
    seq: AtomicU64,
    cancelled: AtomicBool,
    methods: Mutex<Vec<V>>,
    pages: Mutex<VecDeque<V>>,
    searches: Mutex<VecDeque<V>>,
    directory: Mutex<V>,
    group_detail: Mutex<V>,
    mute: Mutex<V>,
    read_status: Mutex<V>,
    status: Mutex<V>,
    reads: Mutex<VecDeque<V>>,
    cancel_on_page: AtomicBool,
    cancel_on_status: AtomicBool,
    advance_on_status: AtomicI64,
    published_revision: AtomicI64,
    cancelled_revision: AtomicI64,
    advance_on_page: AtomicI64,
}
impl Mock {
    fn fixture() -> Arc<Self> {
        let host = Self::default();
        host.at.store(BASE, SeqCst);
        *host.directory.lock().unwrap() =
            ok(json!({"items":oracle()["directory"],"hasMore":true,"nextPageToken":"fixture-2"}));
        *host.mute.lock().unwrap() = ok(json!({}));
        *host.read_status.lock().unwrap() = ok(json!({}));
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
    #[cfg(windows)]
    fn profile_cleanup_ready(&self) -> bool {
        !self.service_lost_before_cleanup.load(SeqCst)
    }
    fn profile_ready(&self) -> bool {
        true
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(SeqCst)
    }
    fn emit(&self, event: V) {
        assert_eq!(event["event"], "state");
        self.published_revision
            .store(n(&event["snapshot"]["revision"]), SeqCst);
    }
    fn call(&self, kind: &str, params: V) -> Result<V> {
        #[cfg(windows)]
        if kind == "profile" {
            if params["operation"] == "reset" && self.service_lost_during_cleanup.load(SeqCst) {
                return Err(safe_error("process"));
            }
            return crate::feishu_profile_operation(
                &self.root.lock().unwrap(),
                &params,
                |_| Ok(()),
            );
        }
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
            "groupMessageType" => self.group_detail.lock().unwrap().clone(),
            "searchMentions" => {
                if self.cancel_on_page.load(SeqCst) {
                    self.cancelled.store(true, SeqCst);
                }
                self.advance(self.advance_on_page.load(SeqCst));
                self.searches
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("unexpected mention search")
            }
            "messageReadStatus" => {
                self.advance(self.advance_on_status.load(SeqCst));
                if self.cancel_on_status.load(SeqCst) {
                    self.cancelled_revision
                        .store(self.published_revision.load(SeqCst), SeqCst);
                    self.cancelled.store(true, SeqCst);
                }
                self.read_status.lock().unwrap().clone()
            }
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
mod counts;
mod mention_schedule;
mod mentions;
mod pagination;
mod quotes;
mod read_status;
mod retention;
mod threads;
#[path = "data/tests.rs"]
mod topic_pages;
fn connected(root: &Scratch, host: &Arc<Mock>) -> Service {
    #[cfg(windows)]
    {
        *host.root.lock().unwrap() = root.0.clone();
    }
    let path = root.0.join("external/v1/feishu/config");
    platform::create_private_dir_all(&path).unwrap();
    let config = path.join("config.json");
    fs::write(
        &config,
        json!({"apps":[{"name":"vesivo","appId":"cli_fixture","dpopMode":"required","brand":"feishu","users":[],"appSecret":{"source":"keychain","id":"appsecret:cli_fixture"}}]}).to_string(),
    )
    .unwrap();
    platform::set_private_file(&config).unwrap();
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
#[cfg(windows)]
#[test]
fn lost_service_never_deletes_account_records_or_permissions_before_confirmed_reset() {
    for (method, confirm) in [
        ("data.clearConfiguration", "CLEAR_LOCAL_CONFIGURATION"),
        ("data.eraseAll", "ERASE_ALL_LOCAL_DATA"),
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut service = connected(&root, &h);
        let _grant = manual(&mut service);
        let before = service.grants().unwrap();
        assert!(!before.is_empty());
        let key = service.active_key().unwrap();
        let path = root.0.join("accounts").join(&key).join("messages.sqlite");
        let config = service.config_instance.clone();
        let profile = service.profile_instance.clone();
        let revision = service.revision().unwrap();
        let params = json!({"confirm":confirm});
        h.service_lost_before_cleanup.store(true, SeqCst);
        let denied = request(&mut service, method, params.clone());
        assert_eq!(denied["error"]["kind"], "unsupported");
        // The refusal itself owns one request receipt, no business change.
        assert_eq!(service.revision().unwrap(), revision + 1);
        assert!(!service.paused && service.verified_connection());
        assert_eq!(service.grants().unwrap(), before);
        h.service_lost_before_cleanup.store(false, SeqCst);
        h.service_lost_during_cleanup.store(true, SeqCst);
        let interrupted = request(&mut service, method, params);
        assert_eq!(interrupted["error"]["kind"], "storage");
        assert!(service.paused && !service.verified_connection());
        assert_eq!(service.active_key().unwrap(), key);
        assert_eq!(service.config_instance, config);
        assert_eq!(service.profile_instance, profile);
        assert_eq!(service.grants().unwrap(), before);
        assert!(path.is_file());
        h.service_lost_before_cleanup.store(true, SeqCst);
        call(&mut service, "data.deleteBodies", json!({}));
        assert_eq!(service.config_instance, config);
    }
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
fn traffic_uses_local_message_hours_across_midnight_even_for_a_delayed_read() {
    use chrono::{Local, TimeZone};
    let root = Scratch::new();
    let host = Mock::fixture();
    let service = connected(&root, &host);
    let midnight = Local
        .with_ymd_and_hms(2026, 12, 21, 0, 0, 0)
        .unwrap()
        .timestamp_millis();
    let now = midnight + 90 * 60_000;
    host.at.store(now, SeqCst);
    let store = service.current_store().unwrap();
    store
        .select_chat(CHAT, "group", midnight / 1000 - 60)
        .unwrap();
    store
        .commit_window(
            CHAT,
            (&[], &[]),
            midnight / 1000 - 60,
            true,
            &mut json!({}),
            now,
        )
        .unwrap();
    let messages = [
        ("om_old", midnight - 1),
        ("om_today", midnight),
        ("om_next", now),
    ]
    .map(|(id, at)| peer(id, at - BASE));
    store
        .commit_window(
            CHAT,
            (&messages, &[]),
            now / 1000,
            false,
            &mut json!({}),
            now,
        )
        .unwrap();
    let traffic = &service.data_counts().unwrap()["traffic"];
    assert_eq!(traffic["days"][6]["start"], midnight);
    assert_eq!(traffic["days"][5]["group"], 1);
    assert_eq!(traffic["days"][6]["group"], 2);
    assert_eq!(traffic["hours"][0]["group"], 1);
    assert_eq!(traffic["hours"][1]["group"], 1);
    assert_eq!(traffic["hours"][23]["group"], 0);
    assert_eq!(traffic["activeToday"], 1);
}

#[test]
fn frozen_js_and_rust_match_directory_paging_messages_ledger_and_deletion() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let trace = oracle();
    // The frozen JS directory has no opaque contact binding. Derive
    // exactly that additional field from its original, synthetic records.
    let account = service.active_key().unwrap();
    let with_binding = |chat: &mut V| {
        let row = items(&trace["directory"])
            .iter()
            .find(|r| r["chatId"] == chat["chatId"])
            .unwrap();
        chat["communicationBinding"] = json!(digest(&json!([
            "communication-binding",
            account,
            row["chatId"],
            row["chatType"],
            row["p2pTargetId"]
        ])));
    };
    let mut page = trace["page"].clone();
    for chat in page["items"].as_array_mut().unwrap() {
        with_binding(chat);
    }
    assert_eq!(discover(&mut service), page);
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
    let mut expected_chat = trace["chat"].clone();
    with_binding(&mut expected_chat);
    assert_eq!(chat, expected_chat);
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
    // Removing bodies does not undo previously counted receipts.
    assert_eq!(data["traffic"], snapshot["data"]["traffic"]);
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
fn opening_a_discovery_dismisses_it_without_acknowledging_a_later_message() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][0]]));
    discover(&mut service);
    *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
    let first = discover(&mut service)["items"][0]["activity"].clone();
    assert_eq!(first["kind"], "discovered");
    let ack = json!({"chatId":CHAT,"activityId":first["id"]});
    call(&mut service, "chats.markRead", ack.clone());
    assert_eq!(
        discover(&mut service)["items"][0]["activity"]["unreadCount"],
        0
    );
    let grant = manual(&mut service);
    h.push(page(json!([])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    h.advance(1000);
    h.push(page(json!([peer("om_new", 500)])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    call(&mut service, "chats.markRead", ack);
    assert_eq!(
        discover(&mut service)["items"][0]["activity"]["unreadCount"],
        1
    );
}

fn card(id: &str, delta: i64) -> V {
    let mut m = peer(id, delta);
    m.as_object_mut().unwrap().remove("text");
    m["msgType"] = json!("interactive");
    m
}

#[test]
fn feishu_paragraphs_project_existing_messages_without_changing_evidence_or_receipts() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let grant = manual(&mut service);
    h.push(page(json!([])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    h.advance(1000);
    let raw = "<p>通知 @_all </p><p>https://a.b/y?x=1&n=2</p>";
    let display = "通知 @所有人\nhttps://a.b/y?x=1&n=2";
    let model = "通知 @_all\nhttps://a.b/y?x=1&n=2";
    let msg = merged(
        peer("om_text", 200),
        &json!({"text":raw,"mentionsAll":true}),
    );
    let rich = merged(
        card("om_card", 300),
        &json!({"richText":raw,"parentId":"om_text"}),
    );
    h.push(page(json!([msg, rich])));
    assert_eq!(run(&mut service, &grant)["ok"], true);

    let rows = call(&mut service, "data.messages", json!({"chatId":CHAT}));
    assert_eq!(rows["messages"][0]["richText"], display);
    assert_eq!(rows["messages"][0]["quote"]["text"], display);
    assert_eq!(rows["messages"][1]["text"], display);
    assert_eq!(rows["messages"][1]["mentionedMe"], true);
    let snapshot = service.snapshot().unwrap();
    let chat = items(&snapshot["chats"])
        .iter()
        .find(|m| m["chatId"] == CHAT)
        .unwrap();
    assert_eq!(chat["activity"]["preview"], display);
    let mut quotes = [
        json!({"chatId":CHAT,"incoming":raw,"arguments":{"parentMessageId":"om_text"}}),
        json!({"chatId":CHAT,"incoming":raw,"source":{"messageIds":["om_text"]}}),
    ];
    service.present_incoming(quotes.iter_mut()).unwrap();
    assert!(quotes.iter().all(|q| q["incoming"] == display));

    let stored = service
        .list_messages(CHAT, Some(&json!(["om_text"])))
        .unwrap();
    let m = &stored[0];
    assert_eq!(m["text"], raw);
    assert_eq!(vision::content_hash(m), sha256(raw));
    let aliases = HashMap::new();
    assert_eq!(model_mentions(raw, m, &aliases), raw);
    assert_eq!(reply_mentions(raw, m, &aliases), model);
    let mine = merged(m.clone(), &json!({"source":"self_unattributed"}));
    assert_eq!(reply_mentions(raw, &mine, &aliases), raw);
    assert!(store::matches_message(
        &json!({"chatId":CHAT,"text":raw}),
        &mine
    ));
    assert!(!store::matches_message(
        &json!({"chatId":CHAT,"text":model}),
        &mine
    ));
}

#[test]
fn display_names_are_local_and_rich_content_is_erasable_without_changing_agent_inputs() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let grant = manual(&mut service);
    h.push(page(json!([])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    h.advance(1000);
    let refs = json!([
        {"key":"@_user_10","openId":"ou_fixture_owner","name":"本人名字"},
        {"key":"@_user_1","openId":"ou_other","name":"小许"},
        {"key":"@_user_2","openId":"ou_fixture_peer"}
    ]);
    let original = "@_user_1 @_user_10 @_user_2 @_user_1 @_all";
    let msg = merged(
        peer("om_text", 200),
        &json!({"text":original,"mentionRefs":refs,"mentionOpenIds":["ou_fixture_owner","ou_other","ou_fixture_peer"]}),
    );
    let legacy = merged(
        peer("om_legacy", 100),
        &json!({"text":"@_user_1 和 @_user_2","mentionOpenIds":["ou_fixture_peer","ou_fixture_owner"]}),
    );
    let c = merged(
        card("om_card", 300),
        &json!({"richText":"<b>审批</b>\n@_user_1 <at id=ou_fixture_peer></at>","mentionRefs":refs}),
    );
    h.push(page(json!([msg, legacy, c])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    let snap = service.snapshot().unwrap();
    let activity = &items(&snap["chats"])
        .iter()
        .find(|c| c["chatId"] == CHAT)
        .unwrap()["activity"];
    assert_eq!(activity["preview"], "<b>审批</b>\n@小许 @合成联系人");
    assert_eq!(activity["mentionedMe"], false);
    assert_eq!(snap["data"]["bodyCount"], 3);
    let rows = call(&mut service, "data.messages", json!({"chatId":CHAT}));
    assert!(!rows.to_string().contains("ou_") && !rows.to_string().contains("mentionRefs"));
    assert_eq!(rows["messages"][0]["richText"], activity["preview"]);
    assert!(rows["messages"][0]["text"].is_null());
    assert_eq!(
        rows["messages"][1]["text"],
        "@小许 @我 @合成联系人 @小许 @所有人"
    );
    assert_eq!(rows["messages"][1]["mentionedMe"], true);
    assert_eq!(rows["messages"][2]["text"], "@合成联系人 和 @我");
    let mut quotes = [
        json!({"chatId":CHAT,"incoming":original,"arguments":{"parentMessageId":"om_text"}}),
        json!({"chatId":CHAT,"incoming":original,"source":{"messageIds":["om_text"]}}),
    ];
    service.present_incoming(quotes.iter_mut()).unwrap();
    for q in quotes {
        assert_eq!(q["incoming"], rows["messages"][1]["text"]);
    }
    let raw = service
        .list_messages(CHAT, Some(&json!(["om_text"])))
        .unwrap();
    assert_eq!(raw[0]["text"], original);
    call(&mut service, "data.deleteBodies", json!({}));
    let raw = service.list_messages(CHAT, None).unwrap();
    assert!(raw.iter().all(|m| m["bodyDeleted"] == true
        && m["text"].is_null()
        && m["richText"].is_null()
        && m["mentionRefs"].is_null()));
    assert_eq!(service.snapshot().unwrap()["data"]["bodyCount"], 0);
}

#[test]
fn restore_requires_a_live_grant_and_exact_existing_message_and_never_replays_activity() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let grant = manual(&mut service);
    let old = card("om_card", -1500);
    h.push(page(json!([
        old,
        peer("om_text", -1200),
        merged(card("om_gone", -1000), &json!({"deleted":true}))
    ])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    let target = |id: &str| json!({"grantId":grant,"chatId":CHAT,"restoreMessageId":id});
    let before = service.current_store().unwrap().chat(CHAT).unwrap();
    assert_eq!(
        request(&mut service, "reading.run", target("om_card"))["error"]["kind"],
        "permission"
    );
    h.advance(1000);
    for id in ["om_unknown", "om_text", "om_gone"] {
        assert_eq!(
            request(&mut service, "reading.run", target(id))["error"]["kind"],
            "permission"
        );
    }
    assert!(h.calls("getMessage").is_empty());
    let updated = merged(
        old,
        &json!({"richText":"**补读** @_user_1","mentionRefs":[{"key":"@_user_1","name":"小陈"}]}),
    );
    h.reads.lock().unwrap().push_back(ok(
        json!({"message":merged(updated.clone(),&json!({"chatId":"oc_wrong"}))}),
    ));
    assert_eq!(
        request(&mut service, "reading.run", target("om_card"))["error"]["kind"],
        "protocol"
    );
    h.advance(1000);
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":updated})));
    let snap = call(&mut service, "reading.run", target("om_card"));
    assert_eq!(snap["readGrants"][0]["usage"][0]["requestsUsed"], 3);
    assert_eq!(snap["data"]["messageCount"], 3);
    assert_eq!(snap["data"]["bodyCount"], 2);
    assert_eq!(snap["data"]["counts"]["total"]["bodyCount"], 2);
    assert_eq!(snap["data"]["counts"]["period"]["bodyCount"], 2);
    assert_eq!(snap["data"]["taskCount"], 0);
    assert!(
        items(&snap["chats"])
            .iter()
            .all(|c| c["activity"].is_null())
    );
    assert_eq!(service.current_store().unwrap().chat(CHAT).unwrap(), before);
    let rows = call(&mut service, "data.messages", json!({"chatId":CHAT}));
    assert_eq!(rows["messages"][2]["richText"], "**补读** @小陈");
    assert!(rows["messages"][2]["canRestore"].is_null());
    assert_eq!(
        h.calls("getMessage"),
        vec![json!({"messageId":"om_card"}); 2]
    );
    assert_eq!(h.calls("listMessages").len(), 1);
}

#[test]
fn restoring_legacy_names_does_not_change_the_text_or_who_can_trigger_a_reply() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    let grant = manual(&mut service);
    let old = merged(
        peer("om_old", -1500),
        &json!({"text":"@_user_1 有空吗？","mentionOpenIds":["ou_missing"]}),
    );
    h.push(page(json!([old])));
    assert_eq!(run(&mut service, &grant)["ok"], true);
    let history =
        |s: &mut Service| call(s, "data.messages", json!({"chatId":CHAT}))["messages"][0].clone();
    let row = history(&mut service);
    assert_eq!(row["text"], "@群成员 有空吗？");
    assert_eq!(row["canRestore"], true);
    h.advance(1000);
    let new = merged(
        old.clone(),
        &json!({
            "mentionRefs":[{"key":"@_user_1","openId":"ou_missing","name":"小蓝"}],
            "mentionOpenIds":["ou_fixture_owner"]
        }),
    );
    h.reads
        .lock()
        .unwrap()
        .push_back(ok(json!({"message":new})));
    call(
        &mut service,
        "reading.run",
        json!({"grantId":grant,"chatId":CHAT,"restoreMessageId":"om_old"}),
    );
    let row = history(&mut service);
    assert_eq!(row["text"], "@小蓝 有空吗？");
    assert_eq!(row["mentionedMe"], false);
    assert!(row["canRestore"].is_null());
    let store = service.current_store().unwrap();
    let stored = store.stored_message(CHAT, "om_old").unwrap().unwrap();
    assert_eq!(stored["text"], old["text"]);
    assert_eq!(stored["mentionOpenIds"], old["mentionOpenIds"]);
    assert_eq!(
        display::resolve(
            "<at ids=ou_missing,ou_fixture_owner></at> <at id=all></at>",
            &stored,
            &store.owner,
            &HashMap::new()
        ),
        "@小蓝 @我 @所有人"
    );
}

#[test]
fn a_new_automatic_grant_and_body_deletion_cannot_restore_historical_content() {
    let root = Scratch::new();
    let h = Mock::fixture();
    let mut service = connected(&root, &h);
    discover(&mut service);
    let start = |s: &mut Service| {
        call(
            s,
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
        )["readGrants"][0]["grantId"]
            .clone()
    };
    let grant = start(&mut service);
    h.advance(2000);
    h.push(page(json!([card("om_old", 1000)])));
    assert_eq!(run(&mut service, s(&grant))["ok"], true);
    call(&mut service, "reading.revoke", json!({"grantId":grant}));
    let next = start(&mut service);
    let restore = |id: &str| json!({"grantId":next,"chatId":CHAT,"restoreMessageId":id});
    assert_eq!(
        request(&mut service, "reading.run", restore("om_old"))["error"]["kind"],
        "permission"
    );
    h.advance(3000);
    h.push(page(json!([card("om_new", 3500)])));
    assert_eq!(run(&mut service, s(&next))["ok"], true);
    h.advance(31000);
    call(&mut service, "data.deleteBodies", json!({}));
    call(&mut service, "runtime.pause", json!({"paused":false}));
    assert_eq!(
        request(&mut service, "reading.run", restore("om_new"))["error"]["kind"],
        "permission"
    );
    assert!(h.calls("getMessage").is_empty());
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
fn only_unrelated_collection_progress_preserves_the_queued_click() {
    for variant in [
        "idle",
        "interrupted",
        "discovery",
        "incoming",
        "directory",
        "renamed",
        "scope",
        "another_write",
    ] {
        let root = Scratch::new();
        let h = Mock::fixture();
        let mut service = connected(&root, &h);
        *h.directory.lock().unwrap() = page(json!([oracle()["directory"][1]]));
        *h.mute.lock().unwrap() = ok(json!({CHAT:false}));
        call(
            &mut service,
            "reading.inbox",
            json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
        );
        service.inbox_tick().unwrap();
        h.advance(2_000);
        h.push(page(json!([])));
        service.inbox_tick().unwrap();
        let revision = service.revision().unwrap();
        let click = json!({"requestId":h.id(),"method":"preferences.save","expectedRevision":revision,
            "params":{"appearance":"dark","defaultMarker":true}});
        match variant {
            "directory" | "renamed" => {
                h.directory.lock().unwrap()["data"]["items"][0]["name"] = json!("新群名")
            }
            "scope" => h.status.lock().unwrap()["data"]["scopes"]
                .as_array_mut()
                .unwrap()
                .push(json!("docx:document:readonly")),
            "interrupted" => h.cancel_on_page.store(true, SeqCst),
            "another_write" => {
                call(
                    &mut service,
                    "preferences.save",
                    json!({"appearance":"light","defaultMarker":false}),
                );
            }
            _ => {}
        }
        h.advance(31_000);
        if matches!(variant, "discovery" | "renamed") {
            call(
                &mut service,
                "chats.discover",
                json!({"chatType":"all","recent":true}),
            );
        } else {
            h.push(page(if variant == "incoming" {
                json!([peer("om_new", 32_000)])
            } else {
                json!([])
            }));
            service.inbox_tick().unwrap();
        }
        h.cancelled.store(false, SeqCst);
        assert!(service.revision().unwrap() > revision);
        let reply = service.handle(&click, false);
        if matches!(variant, "idle" | "interrupted" | "discovery") {
            assert_eq!(reply["ok"], true, "{variant}: {}", reply["error"]);
            assert_eq!(service.preferences["appearance"], "dark");
        } else {
            assert_eq!(reply["error"]["kind"], "conflict", "{variant}");
            assert_ne!(service.preferences["appearance"], "dark");
            assert!(
                !service
                    .db
                    .exists(
                        "SELECT 1 FROM requests WHERE request_id=?",
                        [s(&click["requestId"])]
                    )
                    .unwrap()
            );
        }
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
                (&[peer("om_a", -1000), peer("om_b", -500)], &[]),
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
