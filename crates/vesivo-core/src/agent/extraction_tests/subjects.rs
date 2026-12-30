//! Real inbox, decoding and persistence with a scripted task model.
use super::*;

fn plan(owner: usize, context: &[usize], object: &str, title: &str) -> V {
    json!({"owner":owner,"context":context,"object":object,"title":title,"date":null,"existing":null})
}

#[test]
fn a_subject_from_the_request_survives_renewal_and_named_completion() {
    let (_dir, h, mut v) = setup();
    let original = "样品已寄出，我再找会务确认一下这件事。";
    burst(
        &mut v,
        &h,
        vec![
            incoming(PERSON, "om_ask", "北馆入场时间定下来了吗？"),
            mine(PERSON, "om_me", original),
        ],
    );
    h.push(tasks(json!([plan(
        2,
        &[1],
        "北馆入场时间",
        "向会务确认{object}"
    )])));
    flush(&mut v, &h);
    let input = transcript(&h);
    assert_eq!(input["messages"][0]["candidate"], false);
    assert_eq!(input["messages"][1]["candidate"], true);
    let first = work(&mut v);
    assert_eq!(items(&first).len(), 1);
    assert_eq!(first[0]["title"], "向会务确认北馆入场时间");
    assert_eq!(first[0]["instruction"], original);
    assert_eq!(first[0]["contextMessageIds"], json!(["om_ask"]));
    let stored = v.agent_task(s(&first[0]["taskId"])).unwrap();
    assert_eq!(stored["extractionObject"], "北馆入场时间");
    assert_eq!((h.count(), h.writes()), (1, 0));

    h.feed(
        &mut v,
        mine(PERSON, "om_again", "北馆入场时间我明天再去问。"),
    );
    let mut renewal = plan(3, &[], "北馆入场时间", "再问{object}");
    renewal["existing"] = json!(1);
    renewal["date"] = json!("明天");
    h.push(tasks(json!([renewal])));
    flush(&mut v, &h);
    let updated = work(&mut v);
    assert_eq!(items(&updated).len(), 1);
    assert_eq!(updated[0]["taskId"], first[0]["taskId"]);
    assert_eq!(updated[0]["title"], first[0]["title"]);
    assert!(updated[0]["dueDay"].is_string());

    h.feed(
        &mut v,
        mine(PERSON, "om_done", "北馆入场时间已经确认好了。"),
    );
    h.push(answer(
        r#"{"tasks":[],"completed":[{"owner":4,"existing":1}]}"#,
    ));
    flush(&mut v, &h);
    assert_eq!(transcript(&h)["messages"][3]["canComplete"], 1);
    assert_eq!(work(&mut v)[0]["status"], "completed");
    assert_eq!((h.count(), h.writes()), (3, 0));
}

#[test]
fn vague_objects_and_recipients_cannot_displace_the_subject_or_other_promises() {
    for (mention, object, title) in [
        ("这个问题", "这个问题", "找小陈核对这个问题"),
        ("这个问题", "问题", "找小陈核对问题"),
        ("这个问题", "小陈", "找{object}核对这个问题"),
        ("那件事", "小陈", "把那件事交给小陈"),
        ("这件事", "这件事", "核对{object}"),
        ("它", "它", "核对它"),
        ("that issue", "that issue", "Check that issue"),
    ] {
        let (_dir, h, mut v) = setup();
        burst(
            &mut v,
            &h,
            vec![
                incoming(PERSON, "om_options", "是订金还是尾款？"),
                mine(
                    PERSON,
                    "om_answer",
                    &format!("我找小陈核对{mention}，再整理装箱单。"),
                ),
            ],
        );
        h.push(tasks(json!([
            plan(2, &[1], object, title),
            plan(2, &[], "装箱单", "整理装箱单")
        ])));
        flush(&mut v, &h);
        let saved = work(&mut v);
        assert_eq!(items(&saved).len(), 1, "{title}");
        assert_eq!(saved[0]["title"], "整理装箱单");
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn quoted_subject_and_an_independent_named_item_use_their_own_evidence() {
    let (_dir, h, mut v) = setup();
    let mut reply = mine(GROUP, "om_send", "我把它寄给档案室，随后再整理问题清单。");
    reply["parentId"] = json!("om_file");
    burst(
        &mut v,
        &h,
        vec![
            incoming(GROUP, "om_file", "B-17 验收单谁来寄？"),
            incoming(GROUP, "om_else", "别忘了采购单。"),
            reply,
        ],
    );
    h.push(tasks(json!([
        plan(2, &[1], "B-17 验收单", "将{object}寄给档案室"),
        plan(2, &[], "问题清单", "整理该{object}")
    ])));
    flush(&mut v, &h);
    let input = transcript(&h);
    assert_eq!(input["messages"][1]["replyTo"], 1);
    assert!(!input.to_string().contains("采购单"));
    let all = work(&mut v);
    assert_eq!(items(&all).len(), 2);
    for (title, object) in [
        ("将B-17 验收单寄给档案室", "B-17 验收单"),
        ("整理该问题清单", "问题清单"),
    ] {
        let t = items(&all).iter().find(|t| t["title"] == title).unwrap();
        assert_eq!(
            v.agent_task(s(&t["taskId"])).unwrap()["extractionObject"],
            object
        );
    }
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn a_slot_cannot_import_an_uncited_subject_or_bypass_final_title_checks() {
    for invalid in [
        plan(2, &[], "值班安排", "核对{object}"),
        plan(2, &[1], "休假安排", "核对{object}"),
        plan(2, &[1], "值班安排", "核对{object}及{object}"),
        plan(2, &[1], "值班安排", "{object}"),
        plan(2, &[1], "值班安排", "核对{{object}}"),
        plan(2, &[1], "值班安排", "核对{object}的{date}"),
        plan(2, &[1], "值班安排", "「{object}」"),
        plan(2, &[1], "值班安排", "核对\n{object}"),
        plan(2, &[1], &"甲".repeat(52), "向各个部门核对{object}"),
    ] {
        let (_dir, h, mut v) = setup();
        burst(
            &mut v,
            &h,
            vec![
                incoming(
                    PERSON,
                    "om_shift",
                    &format!("{}的值班安排有调整吗？", "甲".repeat(52)),
                ),
                mine(PERSON, "om_mine", "我先整理日报，再去向各个部门核对。"),
            ],
        );
        h.push(tasks(json!([
            plan(2, &[], "日报", "整理{object}"),
            invalid
        ])));
        flush(&mut v, &h);
        assert_eq!(work(&mut v), json!([]), "{invalid}");
        assert!(v.agent_snapshot().unwrap()["taskExtraction"]["warning"].is_string());
        assert_eq!((h.count(), h.writes()), (1, 0));
    }
}

#[test]
fn an_older_generic_subject_cannot_match_a_new_unquoted_reference() {
    let (_dir, h, mut v) = setup();
    h.feed(
        &mut v,
        mine(PERSON, "om_check", "报销凭证还没齐，我来核实这件事。"),
    );
    h.push(tasks(json!([plan(1, &[], "报销凭证", "核实报销凭证")])));
    flush(&mut v, &h);
    let current = work(&mut v);
    let mut old = v.agent_task(s(&current[0]["taskId"])).unwrap();
    old["title"] = json!("核实这件事");
    old["extractionObject"] = json!("这件事");
    v.save_task(&old).unwrap();
    h.feed(&mut v, mine(PERSON, "om_update", "这件事核实完了。"));
    h.expect_extraction();
    flush(&mut v, &h);
    assert!(transcript(&h)["messages"][1].get("canComplete").is_none());
    assert_eq!(v.agent_task(s(&old["taskId"])).unwrap(), old);
    assert_eq!((h.count(), h.writes()), (2, 0));
}
