use super::*;

fn records(v: &mut Service) -> Vec<V> {
    let logs = call(v, "diagnostics.list", json!({}));
    items(&logs["records"])
        .iter()
        .filter(|r| r["module"] == "关注")
        .cloned()
        .collect()
}

pub(super) fn linked_failure(v: &mut Service, task: &str, code: &str) -> V {
    let rule = &stats(v)["rules"][0];
    assert_eq!(rule["failed"], 1);
    let failure = &rule["failure"];
    assert!(!s(&failure["reason"]).trim().is_empty());
    let id = &failure["diagnosticId"];
    assert!(id.is_string());
    let record = records(v)
        .into_iter()
        .find(|r| r["id"] == *id)
        .expect("a failed batch must link to its own diagnostic");
    assert_eq!(record["task"], task);
    assert_eq!(record["code"], code);
    assert_eq!(record["warn"], true);
    let export = call(v, "diagnostics.export", json!({"id":id,"confirm":true}));
    assert_eq!(export["summary"], record["summary"]);
    record
}

fn retry(v: &mut Service, h: &Mock, response: V) {
    h.advance(1000);
    call(
        v,
        "agent.focusManage",
        json!({"chatId":GROUP,"action":"retry"}),
    );
    let queued = &stats(v)["rules"][0];
    assert_eq!(queued["failed"], 0);
    assert!(queued["failure"].is_null());
    h.push(response);
    v.agent_tick().unwrap();
}

#[test]
fn legacy_failure_is_retryable_after_restart_without_relabeling_new_messages() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_legacy", "旧版未完成的消息"));
    // Old builds persisted only 'failed', with no cause or diagnostic link.
    assert_eq!(
        v.db.execute(
            "UPDATE focus_pending SET state='failed' WHERE mid='om_legacy'",
            [],
        )
        .unwrap(),
        1
    );
    drop(v);
    let mut v = restore(&dir, &h);
    h.feed(&mut v, incoming(GROUP, "om_new", "正常的新消息"));
    let rule = &stats(&v)["rules"][0];
    assert_eq!(rule["pending"], 2);
    assert_eq!(rule["failed"], 1);
    assert!(rule.get("failure").is_none());
    assert!(records(&mut v).is_empty());
    assert_eq!(h.count(), 0);
    call(
        &mut v,
        "agent.focusManage",
        json!({"chatId":GROUP,"action":"retry"}),
    );
    drop(v);

    // A queued owner request survives a restart. The new message must still
    // wait for its own window and must not be logged as a manual retry.
    h.push(reports(&[]));
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    let incoming = &input(&h, 0)["incoming"];
    assert_eq!(items(incoming).len(), 1);
    assert_eq!(incoming[0]["id"], "om_legacy");
    assert_eq!(stats(&v)["rules"][0]["pending"], 1);
    let logs = records(&mut v);
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0]["task"], "重试关注分析");
    h.advance(300_000);
    h.push(reports(&[]));
    v.agent_tick().unwrap();
    assert_eq!(input(&h, 1)["incoming"][0]["id"], "om_new");
    assert_eq!(stats(&v)["rules"][0]["pending"], 0);
    let logs = records(&mut v);
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0]["task"], "关注分析");
    assert_eq!((h.count(), h.writes()), (2, 0));
}

#[test]
fn failed_analysis_and_owner_retries_have_distinct_private_diagnostics() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.push(answer("私密模型输出"));
    h.feed(
        &mut v,
        incoming(GROUP, "om_sensitive", "P0 INC-426 私密原文"),
    );
    let first = linked_failure(&mut v, "关注分析", "invalid_focus");
    assert!(
        items(&first["trail"])
            .iter()
            .any(|step| { step[1] == "校验模型结果" && step[3] == "warn" })
    );
    let original = stats(&v)["rules"][0]["failure"].clone();
    drop(v);
    h.advance(900_000);
    let mut v = restore(&dir, &h);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 1);
    assert_eq!(stats(&v)["rules"][0]["failure"], original);

    retry(
        &mut v,
        &h,
        json!({"ok":false,"error":{"kind":"network","message":"私密服务错误"}}),
    );
    let second = linked_failure(&mut v, "重试关注分析", "network");
    assert_ne!(first["id"], second["id"]);
    let latest = stats(&v)["rules"][0]["failure"].clone();
    assert_ne!(original["reason"], latest["reason"]);
    retry(&mut v, &h, reports(&[report("om_sensitive")]));
    assert_eq!(active(&mut v, GROUP)["sources"], json!(["om_sensitive"]));
    let rule = &stats(&v)["rules"][0];
    assert_eq!(rule["pending"], 0);
    assert_eq!(rule["failed"], 0);
    assert!(rule["failure"].is_null());
    assert_eq!((h.count(), h.writes()), (3, 0));

    let logs = records(&mut v);
    assert_eq!(logs.len(), 3);
    assert!(logs.contains(&first) && logs.contains(&second));
    let completed = logs.iter().find(|r| r["code"] == "ok").unwrap();
    assert_eq!(completed["task"], "重试关注分析");
    assert_eq!(completed["warn"], false);
    assert!(
        items(&completed["trail"])
            .iter()
            .any(|step| { step[1] == "更新本机记录" && step[3] == "ok" })
    );
    let visible = json!([logs, original, latest]).to_string();
    for value in [
        GROUP,
        PEER,
        OWNER,
        "om_sensitive",
        "私密",
        "留意延期",
        "发布审核",
        "INC-426",
        "发布检查未通过",
        s(&rule["ruleId"]),
        s(&rule["modelFingerprint"]),
    ] {
        assert!(
            !visible.contains(value),
            "private value in focus diagnostics"
        );
    }
}

#[test]
fn missing_diagnostic_never_blocks_manual_recovery_or_leaves_a_dead_link() {
    for mode in ["disabled", "cleared", "expired", "write_error"] {
        let (_dir, h, mut v) = setup();
        watch(&mut v, GROUP);
        let settings = call(&mut v, "diagnostics.list", json!({}));
        call(
            &mut v,
            "diagnostics.configure",
            json!({"version":settings["version"],"enabled":mode!="disabled","days":1}),
        );
        if mode == "write_error" {
            v.db.execute_batch(
                "CREATE TEMP TRIGGER deny_log BEFORE INSERT ON settings
                WHEN new.key GLOB 'diagnostics.record:*' BEGIN SELECT RAISE(ABORT,'fixture'); END;",
            )
            .unwrap();
        }
        h.push(answer("invalid"));
        h.feed(&mut v, incoming(GROUP, "om_retry", "P0"));
        if mode == "write_error" {
            v.db.execute_batch("DROP TRIGGER deny_log").unwrap();
        } else if mode != "disabled" {
            let old = linked_failure(&mut v, "关注分析", "invalid_focus");
            if mode == "cleared" {
                let logs = call(&mut v, "diagnostics.list", json!({}));
                call(
                    &mut v,
                    "diagnostics.clear",
                    json!({"version":logs["version"],"confirm":true}),
                );
            } else {
                h.advance(DAY);
                v.cleanup_diagnostics();
            }
            let export = request(
                &mut v,
                "diagnostics.export",
                json!({"id":old["id"],"confirm":true}),
            );
            assert_eq!(export["error"]["kind"], "conflict");
        }
        assert!(records(&mut v).is_empty(), "{mode}");
        let rule = &stats(&v)["rules"][0];
        assert_eq!(rule["failed"], 1);
        assert_eq!(rule["failure"]["reason"], "模型返回的分析结果未通过校验。");
        assert!(rule["failure"].get("diagnosticId").is_none());
        assert!(
            v.focus_rule(&v.active_key().unwrap(), GROUP).unwrap()["failure"]
                .get("reference")
                .is_none()
        );
        retry(&mut v, &h, reports(&[]));
        assert_eq!(stats(&v)["rules"][0]["pending"], 0);
        assert_eq!((h.count(), h.writes()), (2, 0));
        let logs = records(&mut v);
        if mode == "disabled" {
            assert!(logs.is_empty());
        } else {
            assert_eq!(logs.len(), 1);
            assert_eq!(logs[0]["task"], "重试关注分析");
            assert_eq!(logs[0]["code"], "no_change");
            assert_eq!(logs[0]["warn"], false);
        }
    }
}

#[test]
fn private_protocol_detail_is_absent_from_focus_report_and_export() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.push(json!({"ok":false,"error":{"kind":"protocol","message":"fixture private error","protocolDiagnostic":"model_response_incomplete"}}));
    h.feed(&mut v, incoming(GROUP, "om_protocol", "P0"));
    assert_eq!(
        model_call_row(&v)["usage"]["diagnosticCode"],
        "model_response_incomplete"
    );
    let report = linked_failure(&mut v, "关注分析", "protocol").to_string();
    assert!(!report.contains("model_response_incomplete"));
    assert!(!report.contains("fixture private error"));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn incomplete_model_usage_is_distinct_from_missing_chat_permission() {
    let (_dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.push(json!({"ok":true,"message":reports(&[]),"usage":{"promptTokens":7}}));
    h.feed(&mut v, incoming(GROUP, "om_usage", "P0"));
    let record = linked_failure(&mut v, "关注分析", "model_usage");
    assert!(s(&record["lead"]).contains("用量"));
    assert_eq!((h.count(), h.writes()), (1, 0));
}

#[test]
fn a_first_read_failure_spares_later_arrivals_and_keeps_its_diagnostic() {
    let (dir, h, mut v) = setup();
    watch(&mut v, GROUP);
    h.feed(&mut v, incoming(GROUP, "om_first", "第一批"));
    let due = h.now() + 300_000;
    h.feed(&mut v, incoming(GROUP, "om_next", "稍后到达"));
    let next_due = h.now() + 300_000;
    let db = message_db(&dir, &v);
    let original: String = db
        .query_row(
            "SELECT message_json FROM messages WHERE message_id='om_first'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute(
        "UPDATE messages SET message_json='{bad' WHERE message_id='om_first'",
        [],
    )
    .unwrap();
    h.advance(due - h.now());
    assert!(v.focus_take().unwrap().is_none());
    db.execute(
        "UPDATE messages SET message_json=? WHERE message_id='om_first'",
        [original],
    )
    .unwrap();
    let failed = linked_failure(&mut v, "关注分析", "storage");
    let before = &stats(&v)["rules"][0];
    assert_eq!(before["pending"], 2);
    h.advance(next_due - h.now() - 1);
    v.agent_tick().unwrap();
    assert_eq!(h.count(), 0);
    h.advance(1);
    h.push(reports(&[]));
    v.agent_tick().unwrap();
    assert_eq!(input(&h, 0)["incoming"][0]["id"], "om_next");
    let after = &stats(&v)["rules"][0];
    assert_eq!(after["pending"], 1);
    assert_eq!(after["failed"], 1);
    assert_eq!(after["failure"], before["failure"]);
    let logs = records(&mut v);
    assert_eq!(logs.len(), 2);
    assert!(logs.contains(&failed));
    assert!(
        logs.iter()
            .any(|r| r["task"] == "关注分析" && r["code"] == "no_change" && r["warn"] == false)
    );
    assert_eq!((h.count(), h.writes()), (1, 0));
}
