//! A delegation never implicitly dismisses a reply in the conversation.
use super::*;

fn plan_on(v: &mut Service, h: &Mock, source: V, observe: bool) -> V {
    let mut proposal = json!({"kind":"track","stage":"first","title":"支付改造提测",
        "completionCriteria":"取得提测凭据","plan":"跟进直到提测","draft":FIRST,
        "target":1,"candidates":[{"index":1,"reason":"由该会话负责提测。"}]});
    if observe {
        remove(&mut proposal, &["draft"]);
        proposal["stage"] = json!("observe");
        proposal["dueAtMs"] = json!(v.now() + HOUR);
    }
    h.push(answer(&proposal.to_string()));
    let result = call(
        v,
        "tasks.delegate",
        merged(
            source,
            &json!({"action":"plan","instruction":"跟进支付改造直到提测。"}),
        ),
    );
    let t = v.agent_task(s(&result["taskChange"]["taskId"])).unwrap();
    assert_eq!(latest(&t), "om_origin");
    let mut confirm =
        json!({"action":"confirm","taskId":t["taskId"],"version":t["informationVersion"]});
    if !observe {
        confirm["text"] = json!(FIRST);
    }
    confirm
}

fn focus_origin(v: &mut Service, h: &Mock) -> V {
    call(
        v,
        "agent.focusSave",
        json!({"chatId":GROUP,"until":null,"modelFingerprint":fp(),
        "notify":true,"link":true,"role":"支付改造","instruction":"留意延期"}),
    );
    let report = json!({"topic":"INC-426 支付改造","key":"INC-426","title":"提测延期",
        "summary":"提测需要复核","reason":"本人负责支付改造","suggestion":"核对提测时间",
        "status":"open","level":"important","sources":["om_origin"]});
    h.push(answer(&json!({"items":[report]}).to_string()));
    h.feed(
        v,
        incoming(GROUP, "om_origin", "P0 INC-426 支付改造提测可能延期。"),
    );
    let page = call(
        v,
        "agent.focusList",
        json!({"chatId":GROUP,"day":"","offset":0}),
    );
    let item = &page["items"][0];
    call(
        v,
        "agent.focusAction",
        json!({"itemId":item["itemId"],"version":item["version"],"action":"draft"}),
    );
    h.push(answer("我先核对提测范围。"));
    v.agent_tick().unwrap();
    json!({"focusItemId":item["itemId"]})
}

#[test]
fn first_confirmation_preserves_the_exact_pending_reply_until_explicitly_dismissed() {
    for (focus, observe) in [(false, false), (false, true), (true, false)] {
        let (_dir, h, mut v) = setup();
        let source = if focus {
            focus_origin(&mut v, &h)
        } else {
            h.push(answer("我先确认一下。"));
            h.feed(
                &mut v,
                incoming(PERSON, "om_origin", "请核对支付改造提测时间。"),
            );
            json!({"chatId":PERSON,"messageId":"om_origin"})
        };
        let a = approval(&v);
        assert_eq!(a["arguments"]["parentMessageId"], "om_origin");
        let reply = v.agent_task(s(&a["taskId"])).unwrap();
        let confirm = plan_on(&mut v, &h, source, observe);
        let id = s(&confirm["taskId"]);
        let before = v.agent_task(id).unwrap();
        let denied = request(&mut v, "tasks.delegate", confirm.clone());
        assert_eq!(denied["error"]["kind"], "conflict", "{denied}");
        assert!(
            s(&denied["error"]["message"]).contains("无需回复"),
            "{denied}"
        );
        assert_eq!(v.agent_task(id).unwrap(), before);
        assert_eq!(v.agent_task(s(&a["taskId"])).unwrap(), reply);
        assert_eq!(approval(&v), a);
        assert_eq!(h.writes(), 0);
        call(
            &mut v,
            "tasks.inbox",
            json!({"taskId":reply["taskId"],
            "version":reply["informationVersion"],"action":"dismiss","note":""}),
        );
        call(&mut v, "tasks.delegate", confirm.clone());
        v.agent_tick().unwrap();
        assert_eq!(h.writes(), usize::from(!observe));
        assert_eq!(v.agent_task(id).unwrap()["delegation"]["stage"], "waiting");
    }
}

#[test]
fn uncertain_inbox_reply_is_never_retired_or_resent_by_a_delegation() {
    let (_dir, h, mut v) = setup();
    h.push(answer("我先确认一下。"));
    h.feed(
        &mut v,
        incoming(PERSON, "om_origin", "请核对支付改造提测时间。"),
    );
    let a = approval(&v);
    h.lose_reply.store(true, SeqCst);
    approve(&mut v, &a["approvalId"]);
    let id = s(&a["taskId"]);
    let op = v.uncertain_ids(id).unwrap();
    assert_eq!(op.len(), 1);
    let confirm = plan_on(
        &mut v,
        &h,
        json!({"chatId":PERSON,"messageId":"om_origin"}),
        false,
    );
    let before = v.agent_task(id).unwrap();
    let denied = request(&mut v, "tasks.delegate", confirm);
    assert_eq!(denied["error"]["kind"], "conflict", "{denied}");
    assert!(
        s(&denied["error"]["message"]).contains("核对发送结果"),
        "{denied}"
    );
    assert_eq!(v.agent_task(id).unwrap(), before);
    assert_eq!(v.uncertain_ids(id).unwrap(), op);
    assert_eq!(h.writes(), 1);
}

#[test]
fn late_focus_drafts_block_only_their_exact_chat_topic_and_target() {
    for (chat, topic, target, blocks) in [
        (GROUP, "omt_a", "om_origin", true),
        (GROUP, "omt_b", "om_origin", false),
        (GROUP, "omt_a", "om_other", false),
        (OTHER_GROUP, "omt_a", "om_origin", false),
    ] {
        let (_dir, h, mut v) = setup_with_second_group(true);
        let mut t = work(&v, GROUP);
        attach_topic(&mut v, &h, &mut t, "omt_a", "om_origin");
        v.prepare_delegation_message(&mut t, FIRST, Some("om_origin"), "first", true)
            .unwrap();
        let mut reply = v
            .new_task(&json!({"businessKey":"focus-reply:origin","chatId":chat,
            "source":{"type":"message","messageIds":["om_origin",target]}}))
            .unwrap();
        extend(
            &mut reply,
            json!({"status":"waiting_owner","threadId":topic,"focusDraft":{"target":target},
            "rewrite":{"replyText":"我来复核进度。"}}),
        );
        v.save_task(&reply).unwrap();
        assert_eq!(v.dispatch_delegation(&mut t).is_err(), blocks);
        assert_eq!(h.writes(), usize::from(!blocks));
        assert_eq!(v.agent_task(s(&reply["taskId"])).unwrap(), reply);
    }
}
