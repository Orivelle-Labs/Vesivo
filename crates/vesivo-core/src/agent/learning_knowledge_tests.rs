//! De-identified scenarios. Exercise the public learning queue, proposal
//! review and confirmation. The model and the message transport are fixtures.
use super::*;

fn ingest(v: &mut Service, h: &Mock, mut rows: Vec<V>) {
    h.advance(31_000);
    for (i, m) in rows.iter_mut().enumerate() {
        m["chatId"] = json!(GROUP);
        m["createTimeMs"] = json!(h.now() - 1000 + i as i64);
    }
    h.incoming.lock().unwrap().extend(rows);
    let grant = v.grants().unwrap()[0]["grantId"].clone();
    v.read_window(s(&grant), GROUP).unwrap();
}

fn knowledge(kind: &str, title: &str, text: &str, indices: V) -> V {
    json!({"category":"knowledge","knowledgeType":kind,"title":title,
        "text":text,"verification":"pending","indices":indices})
}

fn proposals(v: &Service) -> Vec<V> {
    v.proposals(&v.active_key().unwrap(), None).unwrap()
}

#[test]
fn learning_a_responsibility_stores_just_the_rule_and_keeps_the_source_for_review() {
    let (_dir, h, mut v) = setup();
    let question = "IR 漏洞谁来处理？";
    let reply = "IR 漏洞由供应商负责修复。这次先核对数量，再跟进修复进展。";
    let rule = "IR 漏洞由供应商负责修复。";
    contextual_learning_reply(&mut v, &h, question, reply);
    let note = json!({"category":"knowledge","knowledgeType":"rule","text":rule,
        "verification":"pending","indices":[0],"conflict":false});
    next(&mut v, &h, &json!({"notes":[note]}).to_string());
    let model_request = h.requests.lock().unwrap().last().unwrap().clone();
    assert_eq!(model_request["messages"][0]["content"], LEARNING_PROMPT);
    for prompt in [LEARNING_PROMPT, SUMMARY_PROMPT, REPLY_REVIEW_PROMPT] {
        assert!(prompt.contains("能用一句话说清就只写一句"));
        assert!(prompt.contains("不把一次跟进写成固定流程"));
        assert!(prompt.contains("不写标题、分类前缀"));
        assert!(!prompt.contains("\"title\""));
    }
    let pending = proposals(&v);
    assert_eq!(pending.len(), 1);
    let row = &pending[0];
    assert_eq!(row["text"], rule);
    assert_eq!(row["knowledgeType"], "rule");
    assert_eq!(row["verification"], "pending");
    assert_eq!(row["allowedChatIds"], json!([PERSON]));
    let review = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":row["memoryId"]}),
    );
    assert_eq!(review["messages"][1]["text"], reply);
    for override_field in [
        json!({"verification":"verified"}),
        json!({"knowledgeType":"fact"}),
    ] {
        let invalid = merged(
            json!({"action":"confirm","memoryId":row["memoryId"]}),
            &override_field,
        );
        assert_eq!(request(&mut v, "memory.manage", invalid)["ok"], false);
        assert_eq!(proposals(&v), pending);
    }
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":row["memoryId"]}),
    );
    let account = v.active_key().unwrap();
    assert_eq!(v.memories(&account).unwrap()[0]["text"], rule);
    assert!(learning::applicable(v.memories(&account).unwrap(), GROUP, h.now()).is_empty());
    assert_eq!(h.writes(), 0);
}

#[test]
fn selected_messages_and_reply_review_accept_title_free_knowledge_without_weakening_evidence() {
    let rule = "仅在原单仍占用发票时，先释放占用再提交。";
    let sample = json!({"speaker":"本人","text":rule,"actual":rule});
    let note = json!({"category":"knowledge","knowledgeType":"rule","text":rule,
        "verification":"verified","proof":"实测可用","indices":[0]});
    let result = json!({"notes":[note]}).to_string();
    for notes in [
        learning::conversation::summary_notes(&result, std::slice::from_ref(&sample)),
        learning::conversation::review_notes(&result, &sample),
    ] {
        let rows = notes.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].body,
            json!({"text":rule,"knowledgeType":"rule","verification":"pending"})
        );
    }
}

#[test]
fn personal_handling_needs_two_different_requests_and_explicit_owner_confirmation() {
    let first = "这次争议我亲自和双方谈。";
    let second = "这件分歧我会当面协调。";
    let text = "团队成员发生争议时，优先提醒我亲自沟通。";
    for same_request in [true, false] {
        let (_dir, h, mut v) = setup();
        enable(&mut v);
        ingest(
            &mut v,
            &h,
            vec![
                incoming(GROUP, "om_a", "关于值班安排的争议怎么处理？"),
                merged(mine("om_first", first), &json!({"parentId":"om_a"})),
                incoming(GROUP, "om_b", "关于分工的争议你怎么看？"),
                merged(
                    mine("om_second", second),
                    &json!({"parentId":if same_request {"om_a"} else {"om_b"}}),
                ),
            ],
        );
        let preference = json!({"category":"preference","text":text,"indices":[1,0],
                                "handlingProof":[second,first],"conflict":false});
        let ordinary = json!({"category":"preference","text":"答复以短句为主。","indices":[0],"conflict":false});
        next(&mut v, &h, &json!({"notes":[
            merged(preference.clone(), &json!({"text":"单次接手","indices":[0],"handlingProof":[first]})),
            merged(preference.clone(), &json!({"text":"伪造原话","handlingProof":[second,"我会转交给同事。"]})),
            merged(preference.clone(), &json!({"text":"重复同一回复","indices":[0,0],"handlingProof":[first,first]})),
            preference,ordinary
        ]}).to_string());
        let account = v.active_key().unwrap();
        let notes = proposals(&v);
        assert_eq!(notes.len(), if same_request { 1 } else { 2 }, "{notes:?}");
        assert!(notes.last().unwrap()["source"]["personalHandling"].is_null());
        assert!(v.memories(&account).unwrap().is_empty());
        assert_eq!((h.count(), h.writes()), (1, 0));
        if same_request {
            continue;
        }
        let pending = &notes[0];
        assert_eq!(pending["text"], text);
        assert_eq!(pending["source"]["personalHandling"], true);
        assert_eq!(
            pending["source"]["messageIds"],
            json!(["om_second", "om_first"])
        );
        assert!(!pending.to_string().contains("handlingProof"));
        assert!(!pending.to_string().contains(first));
        assert!(learning::model_note(pending, text)["personalHandling"].is_null());
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":pending["memoryId"]}),
        );
        let approved = &v.memories(&account).unwrap()[0];
        assert_eq!(approved["allowedChatIds"], json!([GROUP]));
        assert!(learning::applicable(vec![approved.clone()], PERSON, NOW).is_empty());
        assert_eq!(
            learning::model_note(approved, text),
            json!({"category":"preference","text":text,"personalHandling":true})
        );
        assert_eq!(task_memory(approved)["personalHandling"], true);
        assert!(learning::model_note(approved, "截短")["personalHandling"].is_null());
        assert!(task_memory(approved)["source"].get("messageIds").is_none());
    }
}

#[test]
fn only_a_matching_frozen_existing_note_can_receive_an_update_offer() {
    for (index, edit, offer) in [(0, false, true), (0, true, false), (9, false, false)] {
        let (_dir, h, mut v) = setup();
        let account = v.active_key().unwrap();
        let text = "排查　任务未执行\n建议换模型做对照。";
        let mut old = merged(
            confirmed_row(&v, "old", text),
            &json!({"kind":"fact","category":"knowledge",
            "knowledgeType":"investigation","verification":"pending"}),
        );
        v.save_memory(&old).unwrap();
        contextual_learning_reply(
            &mut v,
            &h,
            "同一任务换模型后怎样？",
            "切换模型后复测通过，原因仍待核对。",
        );
        let card = merged(
            knowledge(
                "investigation",
                "换模型复测",
                "本次同一任务换模型后复测通过，仍不能据此确定原因。",
                json!([0]),
            ),
            &json!({"verification":"verified","proof":"切换模型后复测通过","relatedIndex":index,"conflict":false,
                   "relation":"complement","mergeDraft":"任务未执行时可换模型对照。本例复测通过，原因待核实。"}),
        );
        next(&mut v, &h, &json!({"notes":[card]}).to_string());
        let notes = proposals(&v);
        assert_eq!(notes.len(), 1);
        let note = &notes[0];
        assert_eq!(note["verification"], "verified");
        assert_eq!(note.get("relatedMemory").is_some(), index == 0);
        let review = call(&mut v, "memory.list", json!({"section":"proposals"}));
        assert!(!review.to_string().contains("mergeDraft"));
        assert!(!review.to_string().contains("citations"));
        assert!(items(&v.agent_snapshot().unwrap()["memorySuggestions"]).is_empty());
        if edit {
            old["text"] = json!("换模型前先核对任务权限。");
            v.save_memory(&old).unwrap();
        }
        call(
            &mut v,
            "memory.manage",
            json!({"action":"confirm","memoryId":note["memoryId"]}),
        );
        assert!(v.memories(&account).unwrap().contains(&old));
        assert_eq!(v.memories(&account).unwrap().len(), 2);
        let state = v.agent_snapshot().unwrap();
        assert_eq!(items(&state["memorySuggestions"]).len(), usize::from(offer));
        if offer {
            assert_eq!(state["memorySuggestions"][0]["kind"], "complement");
        }
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn screenshot_error_is_a_hypothesis_with_a_concrete_test_not_a_resolution() {
    let (_dir, h, mut v) = setup();
    call(
        &mut v,
        "agent.learning",
        merged(config(true, false), &json!({"includeImages":true})),
    );
    ingest(
        &mut v,
        &h,
        vec![
            json!({"messageId":"om_error","sender":{"id":PEER,"type":"user"},"msgType":"image","imageKeys":["img_fixture"]}),
            incoming(GROUP, "om_chatter", "真着急的就直接打电话了"),
            merged(
                mine("om_suggestion", "应该是不兼容DeepSeek，你换gpt试试"),
                &json!({"parentId":"om_error"}),
            ),
            merged(
                mine("om_intent", "我修一下"),
                &json!({"parentId":"om_suggestion"}),
            ),
        ],
    );
    let card = knowledge(
        "investigation",
        "提示「模型或工具返回了不兼容的结果，未继续执行」时切换模型排查",
        "本例怀疑与 DeepSeek 兼容性有关，建议换用 GPT 重试，观察能否继续执行。截图只能确认不兼容提示，尚无重试结果，无法确定原因。",
        json!([0]),
    );
    let filler = json!({"category":"knowledge","case":{"problem":"DeepSeek兼容性问题","conditions":"需修复不兼容问题","action":"修复后更新","result":"本人确认业务已完成"},"indices":[1],"conflict":false});
    next(
        &mut v,
        &h,
        &json!({"notes":[merged(card,&json!({"conflict":false})),filler]}).to_string(),
    );
    let req = h.requests.lock().unwrap()[0].clone();
    let data = parse(s(&req["messages"][1]["content"])).unwrap();
    assert_eq!(items(&data).len(), 2);
    assert_eq!(items(&req["images"]).len(), 1);
    assert_eq!(
        data[1]["context"][0]["text"],
        "应该是不兼容DeepSeek，你换gpt试试"
    );
    assert_eq!(data[0]["imageIndices"], data[1]["imageIndices"]);
    for excluded in ["打电话", "img_fixture", "om_error", "om_suggestion"] {
        assert!(!data.to_string().contains(excluded));
    }
    let notes = proposals(&v);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["verification"], "pending");
    assert_eq!(notes[0]["knowledgeType"], "investigation");
    let query = json!({"section":"source","memoryId":notes[0]["memoryId"]});
    let source = call(&mut v, "memory.list", query);
    assert_eq!(source["messages"][0]["imageCount"], 1);
    assert_eq!(source["messages"][1]["text"], data[0]["actual"]);
    assert_eq!(items(&source["messages"]).len(), 2);
    assert_eq!(h.image_reads.lock().unwrap().len(), 1);
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn each_part_of_the_reinstall_case_has_separate_evidence_status_and_owner_choice() {
    let (dir, h, mut v) = setup();
    ingest(
        &mut v,
        &h,
        vec![
            incoming(GROUP, "om_offer", "需要我过去吗？"),
            mine(
                "om_decide",
                "用户未操作电脑，微信主文件 weixin.exe 被替换，安排重装吧。",
            ),
            incoming(GROUP, "om_done", "可以了，已经重装过了"),
            mine(
                "om_steps",
                "重装后推送 EDR，再用新设备名到管理后台核查上线状态。",
            ),
            incoming(
                GROUP,
                "om_push",
                "EDR 已经推送完成。设备是否上线还没有确认。",
            ),
        ],
    );
    let preview = call(
        &mut v,
        "data.messages",
        json!({"chatId":GROUP,"summary":{"mode":"range","fromMs":NOW,"toMs":NOW+DAY}}),
    );
    let selected = chosen(&preview, &[0, 1, 2, 3, 4]);
    let decision = merged(
        knowledge(
            "decision",
            "微信主文件 weixin.exe 在无人操作时被替换",
            "本例建议安排重装，对方反馈已重装，原因未确认。",
            json!([1, 2]),
        ),
        &json!({"verification":"executed","proof":"已经重装过了"}),
    );
    let push = merged(
        knowledge(
            "procedure",
            "重装后推送 EDR",
            "已推送，设备是否上线还没有确认。",
            json!([3, 4]),
        ),
        &json!({"verification":"verified","proof":"EDR 已经推送完成。设备是否上线还没有确认。"}),
    );
    let verify = knowledge(
        "investigation",
        "核查 EDR 是否上线",
        "用新设备名到管理后台查询。",
        json!([3, 4]),
    );
    h.push(answer(&json!({"notes":[decision,push,verify]}).to_string()));
    call(&mut v, "agent.learnNow", selected);
    v.agent_tick().unwrap();
    let notes = proposals(&v);
    assert_eq!(notes.len(), 3);
    let note = |kind: &str| notes.iter().find(|n| n["knowledgeType"] == kind).unwrap();
    assert_eq!(note("decision")["verification"], "executed");
    assert_eq!(note("procedure")["verification"], "executed");
    assert_eq!(note("investigation")["verification"], "pending");
    assert_eq!(
        note("decision")["source"]["messageIds"],
        json!(["om_decide", "om_done"])
    );
    let account = v.active_key().unwrap();
    assert!(v.memories(&account).unwrap().is_empty());
    let query = json!({"section":"source","memoryId":note("procedure")["memoryId"]});
    let source = call(&mut v, "memory.list", query.clone());
    assert_eq!(items(&source["messages"]).len(), 2);
    assert!(!source.to_string().contains("需要我过去"));
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.text','编辑后的另一项业务') WHERE message_id='om_push'",[]).unwrap(),1);
    let live = call(&mut v, "memory.list", query);
    assert_eq!(items(&live["messages"]).len(), 1);
    assert_eq!(live["unavailableCount"], 1);
    assert!(!live.to_string().contains("编辑后的"));
    call(
        &mut v,
        "memory.manage",
        json!({"action":"confirm","memoryId":note("decision")["memoryId"]}),
    );
    call(
        &mut v,
        "memory.manage",
        json!({"action":"dismiss","memoryId":note("procedure")["memoryId"]}),
    );
    assert_eq!(proposals(&v).len(), 1);
    let saved = v.memories(&account).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["verification"], "executed");
    assert_eq!(saved[0]["allowedChatIds"], json!([GROUP]));
    assert!(crate::learning::applicable(saved, PERSON, h.now()).is_empty());
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn a_closed_task_does_not_create_a_success_and_live_links_can_still_teach() {
    let (_dir, h, mut v) = setup();
    enable(&mut v);
    ingest(
        &mut v,
        &h,
        vec![incoming(
            GROUP,
            "om_advice",
            "导出结果中请按单据号核对差异。",
        )],
    );
    let account = v.active_key().unwrap();
    let policy = v.policy(&account, GROUP).unwrap();
    let mut task = v
        .new_task(
            &json!({"chatId":GROUP,"title":"核对导出","businessKey":"owner:compare",
        "source":{"type":"owner_gui","messageIds":["om_missing"]}}),
        )
        .unwrap();
    task["status"] = json!("completed");
    task["lastProgress"] = json!("已删除的聊天摘录");
    task["result"] =
        json!({"summary":"本人已确认业务完成。","evidence":{"confirmedBy":"owner_gui"}});
    v.save_task(&task).unwrap();
    v.learning_add(&policy, "outcome", s(&task["taskId"]), h.now(), None)
        .unwrap();
    assert_eq!(v.learning_view().unwrap()["ready"], 0);
    assert_eq!(h.count(), 0);
    task["source"]["messageIds"] = json!(["om_advice"]);
    v.save_task(&task).unwrap();
    assert_eq!(v.learning_view().unwrap()["outcomes"], 1);
    let note = merged(
        knowledge("rule", "核对导出差异", "按单据号核对。", json!([0])),
        &json!({"verification":"verified","proof":"本人已确认业务完成","conflict":false}),
    );
    next(&mut v, &h, &json!({"notes":[note]}).to_string());
    let data = h.requests.lock().unwrap()[0]["messages"][1]["content"].clone();
    assert!(s(&data).contains("按单据号核对差异"));
    assert!(!s(&data).contains("已确认业务完成"));
    assert!(!s(&data).contains("已删除的聊天摘录"));
    let pending = proposals(&v);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["verification"], "pending");
    let source = call(
        &mut v,
        "memory.list",
        json!({"section":"source","memoryId":pending[0]["memoryId"]}),
    );
    assert_eq!(items(&source["messages"]).len(), 2);
    assert!(source.to_string().contains("导出结果中"));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn single_reply_review_allows_multiple_notes_but_a_draft_cannot_certify_a_test() {
    let (dir, h, mut v) = setup();
    h.push(answer("切换模型后复测通过。"));
    h.feed(&mut v, incoming(PERSON, "om_model", "执行报错怎么办？"));
    let a = approval(&v);
    let advice = merged(
        knowledge(
            "investigation",
            "返回不兼容",
            "建议换模型复测。",
            json!([0]),
        ),
        &json!({"verification":"verified","proof":"切换模型后复测通过"}),
    );
    let record = knowledge(
        "procedure",
        "如何对照",
        "重试时使用相同任务，记录错误。",
        json!([0]),
    );
    h.push(answer(&json!({"notes":[advice,record]}).to_string()));
    call(
        &mut v,
        "approvals.decide",
        json!({"approvalId":a["approvalId"],"decision":"approve","review":true,
        "replyText":"建议切换模型，用相同任务复测，记录错误。"}),
    );
    v.agent_tick().unwrap();
    v.agent_tick().unwrap();
    let notes = proposals(&v);
    assert_eq!(notes.len(), 2);
    assert!(
        notes
            .iter()
            .all(|n| n["verification"] == "pending" && n["source"]["type"] == "reply_review")
    );
    let query = json!({"section":"source","memoryId":notes[0]["memoryId"]});
    let before = call(&mut v, "memory.list", query.clone());
    assert_eq!(items(&before["messages"]).len(), 2);
    let db = message_db(&dir, &v);
    assert_eq!(db.execute("UPDATE messages SET message_json=json_set(message_json,'$.text','修改后的提问') WHERE message_id='om_model'",[]).unwrap(),1);
    let after = call(&mut v, "memory.list", query);
    assert_eq!(after["unavailableCount"], 1);
    assert_eq!(items(&after["messages"]).len(), 1);
    assert!(!after.to_string().contains("修改后的"));
    assert!(v.memories(&v.active_key().unwrap()).unwrap().is_empty());
    assert_eq!((h.count(), h.writes()), (2, 1)); // exactly the mock-approved reply
}
