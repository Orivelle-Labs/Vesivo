//! Full product requests plus the production scheduler and both local ledgers.
//! The only host here is tests::Mock. Nothing connects to Feishu or a model.
use super::*;
use chrono::TimeZone;
#[path = "tests/communication.rs"]
mod communication;
#[path = "tests/feedback_acceptance.rs"]
mod feedback_acceptance;
#[path = "tests/lifecycle.rs"]
mod lifecycle;
#[path = "tests/owner.rs"]
mod owner;
#[path = "tests/routing.rs"]
mod routing;

const INSTRUCTION: &str = "跟进支付改造，本周五提测，协调阻塞直到交付。";
const DRAFT: &str = "支付改造本周五可以提测吗？";
const FOLLOW: &str = "现在主要卡在哪里，预计什么时候能提测？";
fn fixture() -> (Dir, Arc<Mock>, Service) {
    setup_at(
        true,
        Local
            .with_ymd_and_hms(2026, 12, 23, 10, 0, 0)
            .unwrap()
            .timestamp_millis(),
    )
}
fn suggestion(kind: &str) -> V {
    json!({"kind":kind,"stage":"first","title":"支付改造提测","completionCriteria":"拿到明确答复或交付凭据",
        "draft":DRAFT,"plan":"核实原定提测日期，延期时核实阻塞和新排期。","originalDue":"本周五",
        "target":1,"candidates":[{"index":1,"reason":"由该团队负责交付。"}]})
}
fn respond(h: &Mock, body: V) {
    h.push(answer(&body.to_string()));
}
fn todo(v: &Service, id: &V) -> V {
    v.agent_task(s(id)).unwrap()
}
fn detail(v: &mut Service, id: &V) -> V {
    call(v, "tasks.get", json!({"taskId":id}))
}
fn plan(v: &mut Service, h: &Mock, chat: &str, body: V) -> V {
    respond(h, body);
    let res = call(
        v,
        "tasks.delegate",
        json!({"action":"plan","instruction":INSTRUCTION,"chatId":chat}),
    );
    let id = res["taskChange"]["taskId"].clone();
    assert!(stable_id(&id));
    assert!(
        res["agent"]["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["delegationState"].is_null() && t["delegationAnalysis"].is_null())
    );
    id
}
fn change(v: &mut Service, id: &V, action: &str, fields: V) -> V {
    let p = merged(
        json!({"action":action,"taskId":id,"version":todo(v,id)["informationVersion"]}),
        &fields,
    );
    call(v, "tasks.delegate", p)
}
fn confirm(v: &mut Service, id: &V, body: &str) {
    change(v, id, "confirm", json!({"text":body}));
    assert_eq!(todo(v, id)["status"], "queued");
    v.agent_tick().unwrap();
}
fn start(v: &mut Service, h: &Mock, chat: &str) -> V {
    let id = plan(v, h, chat, suggestion("coordinate"));
    let before = h.writes();
    confirm(v, &id, DRAFT);
    assert_eq!(h.writes(), before + 1, "{}", todo(v, &id));
    assert_eq!(todo(v, &id)["delegation"]["stage"], "waiting");
    id
}
fn quote(chat: &str, id: &str, body: &str, index: usize) -> V {
    merged(
        incoming(chat, id, body),
        &json!({"parentId":format!("om_sent_{index}")}),
    )
}
fn consume(v: &mut Service, h: &Mock, m: V, proposed: V) {
    respond(h, proposed);
    h.feed(v, m);
    // Mock::feed places messages 100 ms before the end of a whole-second read window.
    h.advance(3000);
    v.agent_tick().unwrap();
}
fn global(v: &mut Service, rule: &str) {
    call(v, "agent.replies", json!({"scope":"both","delivery":rule}));
}
fn follow() -> V {
    json!({"action":"follow","summary":"提测可能延期，需要核实原因和新排期。","target":1,"draft":FOLLOW,"evidence":[1]})
}

#[test]
fn confirm_across_empty_reads_keeps_the_review_and_dispatches_once() {
    let (_d, h, mut v) = fixture();
    let id = plan(&mut v, &h, PERSON, suggestion("notify"));
    let version = todo(&v, &id)["informationVersion"].clone();
    let seen = v.revision().unwrap();
    let r = json!({"requestId":v.id(),"method":"tasks.delegate","expectedRevision":seen,
        "params":{"action":"confirm","taskId":id,"version":version,"text":DRAFT}});
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    for chat in [PERSON, GROUP] {
        h.advance(31_000);
        v.read_window(s(&grant), chat).unwrap();
    }
    assert!(v.only_read_progress(seen, v.revision().unwrap()));
    let result = v.handle(&r, false);
    assert_eq!(result["ok"], true, "{}", result["error"]);
    assert_eq!(v.handle(&r, false)["duplicate"], true);
    assert_eq!(
        request(&mut v, "tasks.delegate", r["params"].clone())["ok"],
        false
    );
    assert_eq!(h.writes(), 0);
    v.agent_tick().unwrap();
    assert_eq!(h.writes(), 1);
}

#[test]
fn stale_initial_review_reopens_the_same_task_for_explicit_replanning() {
    for observe in [false, true] {
        let (_d, h, mut v) = fixture();
        let mut proposed = suggestion("track");
        let mut fields = json!({"text":DRAFT});
        if observe {
            remove(&mut proposed, &["draft"]);
            proposed["stage"] = json!("observe");
            fields = json!({});
        }
        let id = plan(&mut v, &h, GROUP, proposed.clone());
        let initial = detail(&mut v, &id);
        assert!(!yes(&initial["delegation"]["needsRefresh"]));
        let p = merged(
            json!({"taskId":id,"version":initial["informationVersion"],"action":"confirm"}),
            &fields,
        );
        let r = json!({"requestId":v.id(),"method":"tasks.delegate","expectedRevision":v.revision().unwrap(),"params":p});
        h.feed(
            &mut v,
            incoming(GROUP, "om_change", "支付改造提测日期有变。"),
        );
        let grant = v.grants().unwrap()[0]["grantId"].clone();
        h.advance(31_000);
        v.read_window(s(&grant), GROUP).unwrap();
        assert_eq!(v.handle(&r, false)["error"]["code"], "stale_revision");
        let refused = request(&mut v, "tasks.delegate", p.clone());
        assert_eq!(
            refused["error"]["message"],
            "相关会话或消息已变化，请重新生成计划。"
        );
        let reopened = call(
            &mut v,
            "tasks.delegate",
            json!({"action":"plan","instruction":INSTRUCTION,"chatId":GROUP}),
        );
        assert_eq!(reopened["taskChange"], json!({"taskId":id,"existing":true}));
        assert_eq!(detail(&mut v, &id)["delegation"]["needsRefresh"], true);
        assert_eq!((h.writes(), h.count()), (0, 1));

        respond(&h, proposed);
        change(&mut v, &id, "plan", json!({"instruction":INSTRUCTION}));
        let fresh = detail(&mut v, &id);
        assert_eq!(fresh["chatId"], GROUP);
        assert!(!yes(&fresh["delegation"]["needsRefresh"]));
        assert_eq!(request(&mut v, "tasks.delegate", p)["ok"], false);
        assert_eq!((h.writes(), h.count()), (0, 2));
        change(&mut v, &id, "confirm", fields);
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(!observe));
    }
}

#[test]
fn first_manual_confirmation_uses_the_current_grant_before_any_send_is_available() {
    let (_d, h, mut v) = fixture();
    let id = plan(&mut v, &h, PERSON, suggestion("notify"));
    let task = todo(&v, &id);
    let view = v.snapshot().unwrap();
    assert_eq!(view["agent"]["replySettings"]["delivery"], "review");
    assert!(contains(
        &view["connection"]["grantedCapabilities"],
        "reply"
    ));
    assert_eq!(view["connection"]["sendAvailable"], false);
    assert_eq!(task["delegation"]["stage"], "first");

    h.missing_send_scope.store(true, SeqCst);
    v.assert_current_binding().unwrap();
    let denied = request(
        &mut v,
        "tasks.delegate",
        json!({"action":"confirm","taskId":id,"version":task["informationVersion"],"text":DRAFT}),
    );
    assert_eq!(denied["error"]["kind"], "permission");
    assert_eq!(todo(&v, &id), task);
    assert_eq!(h.writes(), 0);

    h.missing_send_scope.store(false, SeqCst);
    v.assert_current_binding().unwrap();
    confirm(&mut v, &id, DRAFT);
    assert_eq!(h.writes(), 1);
}

#[test]
fn first_message_requires_an_exact_revision_and_deduplicates_even_with_global_auto() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = plan(&mut v, &h, PERSON, suggestion("notify"));
    let task = detail(&mut v, &id);
    assert_eq!(task["delegation"]["confirmed"], false);
    assert_eq!(task["delegation"]["stage"], "first");
    let duplicate = call(
        &mut v,
        "tasks.delegate",
        json!({"action":"plan","chatId":PERSON,"instruction":INSTRUCTION}),
    );
    assert_eq!(
        duplicate["taskChange"],
        json!({"taskId":id,"existing":true})
    );
    v.agent_tick().unwrap();
    assert_eq!((h.writes(), h.count()), (0, 1));
    for p in [
        json!({"action":"confirm","taskId":id,"version":0,"text":DRAFT}),
        json!({"action":"confirm","taskId":id,"version":task["informationVersion"],"chatId":GROUP,"text":DRAFT}),
        json!({"action":"plan","instruction":INSTRUCTION,"mode":"auto"}),
        json!({"action":"confirm","taskId":id,"version":task["informationVersion"]}),
        json!({"action":"complete","taskId":id,"version":task["informationVersion"]}),
    ] {
        assert_eq!(request(&mut v, "tasks.delegate", p)["ok"], false);
    }
    assert_eq!(
        request(
            &mut v,
            "tasks.control",
            json!({"action":"resume","taskId":id})
        )["ok"],
        false
    );
    let edited = "主管好，我明天下午请假半天，已安排好交接。";
    let approved =
        json!({"action":"confirm","taskId":id,"version":task["informationVersion"],"text":edited});
    call(&mut v, "tasks.delegate", approved.clone());
    assert_eq!(
        request(&mut v, "tasks.delegate", approved.clone())["ok"],
        false
    );
    v.agent_tick().unwrap();
    assert_eq!(request(&mut v, "tasks.delegate", approved)["ok"], false);
    let end = detail(&mut v, &id);
    assert_eq!(end["status"], "completed", "{end}");
    assert_eq!(
        end["result"]["evidence"]["confirmedBy"],
        "platform_readback"
    );
    assert_eq!(end["delegation"]["events"][0]["text"], edited);
    assert_eq!(h.writes(), 1);
    assert_eq!(no_marker(&h.sent.lock().unwrap()[0]["text"]), edited);
    assert!(
        h.requests
            .lock()
            .unwrap()
            .iter()
            .all(|q| items(&q["tools"]).is_empty())
    );
}

#[test]
fn delay_then_verified_cross_chat_coordination_returns_to_original_group() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, GROUP);
    let directory = v.delegation_directory(&v.active_key().unwrap()).unwrap();
    let target = 2 + directory
        .iter()
        .filter(|(_, c)| c["chatId"] != GROUP)
        .position(|(_, c)| c["chatId"] == OTHER_GROUP)
        .unwrap();
    consume(
        &mut v,
        &h,
        quote(
            GROUP,
            "om_delay",
            "支付改造卡在测试环境，预计下周二提测，需要运维协助。",
            0,
        ),
        json!({"action":"expand","summary":"受测试环境影响，提测有延期风险。","evidence":[1],
            "blocker":"卡在测试环境","estimate":"下周二","reason":"向运维核实环境恢复时间。","target":target,
            "draft":"支付改造的测试环境什么时候能恢复？"}),
    );
    let pending = detail(&mut v, &id);
    assert_eq!(pending["delegation"]["stage"], "expand", "{pending}");
    assert_eq!(pending["chatId"], OTHER_GROUP);
    assert_eq!(pending["delegation"]["originalDue"], "本周五");
    assert_eq!(pending["delegation"]["estimate"], "下周二");
    assert_eq!(pending["delegation"]["blocker"], "卡在测试环境");
    assert_eq!(h.writes(), 1);
    confirm(&mut v, &id, s(&pending["delegation"]["draft"]));
    assert_eq!(h.writes(), 2, "{}", todo(&v, &id));
    assert_eq!(h.sent.lock().unwrap()[1]["chatId"], OTHER_GROUP);
    consume(
        &mut v,
        &h,
        quote(
            OTHER_GROUP,
            "om_help",
            "支付改造测试环境今天 17 点恢复。",
            1,
        ),
        json!({"action":"follow","summary":"环境今天恢复，请项目组确认交付影响。","target":1,
            "draft":"支付改造提测时间现在可以确定了吗？","evidence":[1]}),
    );
    let back = detail(&mut v, &id);
    assert_eq!(back["chatId"], GROUP, "{back}");
    assert_eq!(back["delegation"]["stage"], "follow");
    assert_eq!(items(&back["delegation"]["contacts"]).len(), 2);
    assert_eq!(back["delegation"]["estimate"], "下周二");
    confirm(&mut v, &id, s(&back["delegation"]["draft"]));
    assert_eq!(h.writes(), 3, "{}", todo(&v, &id));
    assert_eq!(h.sent.lock().unwrap()[2]["chatId"], GROUP);
    consume(
        &mut v,
        &h,
        quote(GROUP, "om_done", "支付改造已提测，构建 273 已通过验收。", 2),
        json!({"action":"complete","summary":"已提测，构建 273 已通过验收。","proof":"构建 273 已通过验收","evidence":[1]}),
    );
    let done = detail(&mut v, &id);
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(items(&done["delegation"]["events"]).len(), 6);
    assert_eq!(items(&done["sourceMessages"]).len(), 6);
    assert_eq!(done["delegation"]["originalDue"], "本周五");
    assert_eq!(done["delegation"]["estimate"], "下周二");
    assert_eq!(h.writes(), 3);
    let account = v.active_key().unwrap();
    assert!(
        v.agent_tasks(&account, None)
            .unwrap()
            .iter()
            .all(|t| !is_inbox(t) && t["delegationAnalysis"].is_null())
    );
    assert!(
        v.agent_tasks(&account, Some(OTHER_GROUP))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn review_draft_does_not_become_automatic_when_the_global_preference_changes() {
    let (_d, h, mut v) = fixture();
    let id = start(&mut v, &h, PERSON);
    consume(
        &mut v,
        &h,
        quote(PERSON, "om_late", "支付改造可能要晚。", 0),
        follow(),
    );
    let draft = todo(&v, &id);
    assert_eq!(draft["delegation"]["stage"], "follow", "{draft}");
    global(&mut v, "auto");
    v.agent_tick().unwrap();
    assert_eq!(todo(&v, &id)["delegation"]["stage"], "follow");
    assert_eq!(h.writes(), 1);
    confirm(&mut v, &id, FOLLOW);
    assert_eq!(h.writes(), 2);
}

#[test]
fn auto_is_bound_to_a_fresh_necessary_question_for_a_confirmed_contact() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let id = start(&mut v, &h, PERSON);
    respond(&h, follow());
    respond(
        &h,
        json!({"routine":true,"necessary":true,"newDisclosure":false,"ownerDecision":false}),
    );
    h.feed(&mut v, quote(PERSON, "om_late", "支付改造可能延期。", 0));
    h.advance(3000);
    v.agent_tick().unwrap();
    let ready = todo(&v, &id);
    assert_eq!(ready["delegation"]["stage"], "sending", "{ready}");
    v.agent_tick().unwrap();
    assert_eq!(h.writes(), 2, "{}", todo(&v, &id));
    assert_eq!(h.count(), 3);
    assert!(
        h.requests
            .lock()
            .unwrap()
            .iter()
            .all(|q| q["tools"] == json!([]))
    );
}

#[test]
fn observe_confirmation_never_grants_permission_to_send_a_first_message() {
    let (_d, h, mut v) = fixture();
    global(&mut v, "auto");
    let mut watch = suggestion("track");
    remove(&mut watch, &["draft"]);
    watch["stage"] = json!("observe");
    let id = plan(&mut v, &h, PERSON, watch);
    assert_eq!(
        request(
            &mut v,
            "tasks.delegate",
            json!({"taskId":id,"action":"confirm","version":1,"text":"越过观察"})
        )["ok"],
        false
    );
    change(&mut v, &id, "confirm", json!({}));
    consume(
        &mut v,
        &h,
        incoming(PERSON, "om_risk", "支付改造提测有风险。"),
        follow(),
    );
    let first = todo(&v, &id);
    assert_eq!(first["delegation"]["stage"], "first", "{first}");
    assert_eq!(h.writes(), 0);
    confirm(&mut v, &id, FOLLOW);
    assert_eq!(h.writes(), 1);
}
