use super::*;
const DOC: &str = "https://fixture.feishu.cn/docx/DocFixture01";
const WIKI: &str = "https://fixture.feishu.cn/wiki/NodeFixture01";
fn setting(v: &mut Service, yes: bool) {
    call(
        v,
        "agent.replies",
        json!({"scope":"both","delivery":"auto","cloudDocuments":yes}),
    );
}
fn link(chat: &str, id: &str, urls: &[&str]) -> V {
    merged(
        incoming(chat, id, &urls.join(" ")),
        &json!({"cloudLinks":urls}),
    )
}
fn input(h: &Mock) -> V {
    parse(s(
        &h.requests.lock().unwrap().last().unwrap()["messages"][1]["content"]
    ))
    .unwrap()
}
#[test]
fn cloud_turn_review_is_mandatory_and_only_metadata_is_stored() {
    let (_dir, h, mut v) = setup();
    setting(&mut v, true);
    h.push(answer("建议核对保留期限。"));
    h.feed(&mut v, link(PERSON, "om_cloud", &[WIKI, DOC, DOC]));
    assert_eq!(h.writes(), 0);
    let t = first(&v);
    assert_eq!(
        input(&h)["cloudDocuments"][0]["text"],
        "合成正文仅用于本轮：保留期限为二十七日",
        "{t}"
    );
    assert_eq!(
        h.cloud_calls
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p["name"] == "documentBody")
            .count(),
        1
    );
    assert_eq!(t["cloudDocuments"][0]["title"], "合成政策");
    assert!(
        !v.a_context(s(&t["taskId"]))
            .unwrap()
            .to_string()
            .contains("合成正文")
    );
    assert!(!v.agent_snapshot().unwrap().to_string().contains("合成正文"));
    let a = approval(&v);
    approve(&mut v, &a["approvalId"]);
    assert_eq!(h.writes(), 1, "{}", first(&v));
    call(&mut v, "data.deleteBodies", json!({}));
    assert!(
        !v.agent_snapshot()
            .unwrap()
            .to_string()
            .contains("DocFixture01")
    );
}
#[test]
fn cloud_changes_or_revocation_cannot_dispatch_an_old_draft() {
    for change in ["content", "revoke", "wiki", "message"] {
        let (_dir, h, mut v) = setup();
        setting(&mut v, true);
        h.push(answer("看过了。"));
        h.feed(&mut v, link(PERSON, "om_one", &[WIKI]));
        let a = approval(&v);
        match change {
            "revoke" => {
                setting(&mut v, false);
                assert_eq!(
                    request(
                        &mut v,
                        "approvals.decide",
                        json!({"approvalId":a["approvalId"],"decision":"approve"})
                    )["ok"],
                    false
                );
                continue;
            }
            "message" => {
                h.incoming.lock().unwrap().last_mut().unwrap()["cloudLinks"] = json!([DOC])
            }
            "wiki" => {
                h.cloud_replies.lock().unwrap().insert("cloudWiki".into(),ok(json!({"type":"docx","nodeToken":"NodeFixture01","documentId":"NewFixture00","title":"政策"})));
            }
            _ => {
                h.cloud_replies
                    .lock()
                    .unwrap()
                    .insert("documentBody".into(), ok(json!({"content":"内容已变化"})));
            }
        }
        approve(&mut v, &a["approvalId"]);
        assert_eq!(h.writes(), 0, "{change}");
        assert_eq!(first(&v)["status"], "waiting_owner");
    }
}
#[test]
fn disabled_by_default_and_never_discovers_other_documents() {
    let (_dir, h, mut v) = setup();
    h.push(answer("请补充需求。"));
    h.feed(&mut v, link(PERSON, "om_old", &[DOC]));
    assert!(h.cloud_calls.lock().unwrap().is_empty());
    assert!(input(&h)["cloudDocuments"].is_null());
    assert_eq!(
        request(
            &mut v,
            "agent.replies",
            json!({"scope":"both","delivery":"review","cloudDocuments":"yes"})
        )["ok"],
        false
    );
    setting(&mut v, true);
    h.push(answer("哪个版本？"));
    h.feed(&mut v, incoming(PERSON, "om_again", "更新了吗？"));
    assert!(h.cloud_calls.lock().unwrap().is_empty());
}
#[test]
fn denied_document_is_explicit_and_never_auto_sent() {
    let (_dir, h, mut v) = setup();
    setting(&mut v, true);
    h.cloud_replies.lock().unwrap().insert(
        "documentMeta".into(),
        json!({"ok":false,"kind":"permission"}),
    );
    h.push(answer("暂时看不到，可以开放阅读吗？"));
    h.feed(&mut v, link(PERSON, "om_no", &[DOC]));
    assert_eq!(input(&h)["cloudDocuments"][0]["unavailable"], "permission");
    assert_eq!(h.writes(), 0);
    assert_eq!(first(&v)["cloudDocuments"][0]["status"], "permission");
}
#[test]
fn cloud_group_mention_and_followup_are_bound_to_same_turn() {
    let (_dir, h, mut v) = setup();
    setting(&mut v, true);
    h.feed(&mut v, link(GROUP, "om_share", &[DOC]));
    assert!(h.cloud_calls.lock().unwrap().is_empty());
    h.push(answer("请核对期限。"));
    h.feed(
        &mut v,
        merged(
            incoming(GROUP, "om_ask", "第二段呢？"),
            &json!({"mentionOpenIds":[OWNER]}),
        ),
    );
    assert_eq!(input(&h)["cloudDocuments"][0]["messageId"], "om_share");
    assert_eq!(approval(&v)["arguments"]["parentMessageId"], "om_ask");
    assert_eq!(h.writes(), 0);
}
