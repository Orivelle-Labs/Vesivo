//! Offline parity for test/cli/adapter, phase2/connection-output and
//! phase3/integration/{wiki-adapter,agent-adapter}. No test runs lark-cli.
use super::*;
fn cli(name: &str, p: &V) -> Plan {
    build::plan(name, p).unwrap()
}
fn parse(name: &str, p: &V, raw: V, err: &str, exit: i32) -> V {
    parse::handle(
        name,
        p,
        &cli(name, p),
        Ok(Output {
            stdout: Zeroizing::new(serde_json::to_vec(&raw).unwrap()),
            stderr: Zeroizing::new(err.as_bytes().to_vec()),
            exit: Some(exit),
        }),
    )
}
fn envelope(name: &str, p: &V, d: V) -> V {
    parse(
        name,
        p,
        json!({"ok":true,"identity":"user","data":d}),
        "",
        0,
    )
}
fn query(plan: &Plan) -> V {
    let i = plan.args.iter().position(|x| x == "--params").unwrap();
    serde_json::from_str(&plan.args[i + 1]).unwrap()
}
fn body(plan: &Plan) -> V {
    serde_json::from_slice(&plan.input).unwrap()
}
fn history() -> V {
    json!({"chatId":"oc_fixture","startTimeSec":1700000000,"endTimeSec":1700000010,"pageSize":1})
}

#[test]
fn mention_search_is_a_bounded_user_read_and_returns_only_platform_ids() {
    let name = "searchMentions";
    let p = json!({"chatIds":["oc_one","oc_two"],"pageSize":20,"pageToken":"older",
        "startTimeSec":1700000000,"endTimeSec":1700000010});
    let read = cli(name, &p);
    assert!(!read.write && !read.dry);
    assert_eq!(
        &read.args[..7],
        [
            "api",
            "POST",
            "/open-apis/im/v1/messages/search",
            "--as",
            "user",
            "--format",
            "json"
        ]
    );
    assert_eq!(query(&read), json!({"page_size":20,"page_token":"older"}));
    assert_eq!(
        body(&read),
        json!({"query":"","filter":{
            "chat_ids":["oc_one","oc_two"],"is_at_me":true,
            "time_range":{"start_time":"2023-11-14T22:13:20+00:00","end_time":"2023-11-14T22:13:30+00:00"}
        }})
    );
    assert!(build::plan("beginLogin", &json!({"scopes":["search:message"]})).is_some());
    for (field, value) in [
        ("chatIds", json!([])),
        ("chatIds", json!(["oc_one", "oc_one"])),
        ("chatIds", json!(["ou_user"])),
        (
            "chatIds",
            json!((0..11).map(|i| format!("oc_{i}")).collect::<Vec<_>>()),
        ),
        ("startTimeSec", json!(0)),
        ("endTimeSec", json!(1699999999)),
        ("endTimeSec", json!(1700800000)),
        ("query", json!("private")),
        ("isAtMe", json!(false)),
        ("pageSize", json!(51)),
        ("pageToken", json!(1)),
    ] {
        let mut invalid = p.clone();
        invalid[field] = value;
        assert!(build::plan(name, &invalid).is_none(), "{field}");
    }
    let hits = json!([{"meta_data":{"message_id":"om_hit","sender_id":"ou_hidden"},"highlight":"discard"}]);
    for page_key in ["page_token", "next_page_token"] {
        let result = envelope(
            name,
            &p,
            json!({"items":hits,"has_more":true,(page_key):"next"}),
        );
        assert_eq!(
            result["data"],
            json!({"items":["om_hit"],"hasMore":true,"nextPageToken":"next"})
        );
    }
    assert_eq!(
        envelope(name, &p, json!({"items":[],"has_more":false}))["data"]["items"],
        json!([])
    );
    for invalid in [
        json!({"items":[],"has_more":true}),
        json!({"items":hits,"has_more":true,"page_token":"older"}),
        json!({"items":[{"message_id":"om_unverified"}],"has_more":false}),
        json!({"items":[{"meta_data":{"message_id":"oc_chat"}}],"has_more":false}),
        json!({"items":hits,"has_more":"false"}),
    ] {
        assert_eq!(envelope(name, &p, invalid)["kind"], "protocol");
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn slide_picture_requires_one_matching_page_and_real_image_bytes() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let png = include_bytes!("../../../../src-tauri/icons/icon.png");
    let jpg = include_bytes!("../../../../evidence/phase2/screenshots/overview-light.jpg");
    let name = "cloudSlidePicture";
    for (key, slide, format, image) in [
        ("slide_number", json!(2), 1, png.as_slice()),
        ("slide_id", json!("sld_fixture"), 2, jpg.as_slice()),
    ] {
        let p = json!({"documentId":"SlideFixture01", "slide":slide});
        let read = cli(name, &p);
        assert!(!read.write);
        assert_eq!(read.cap, 8 * 1024 * 1024);
        assert_eq!(
            read.args,
            [
                "api",
                "POST",
                "/open-apis/slides_ai/v1/xml_presentations/SlideFixture01/slide_images",
                "--as",
                "user",
                "--format",
                "json",
                "--data",
                "-"
            ]
        );
        assert_eq!(body(&read), json!({(format!("{key}s")):[slide]}));
        let page =
            json!({(key):slide, "format":format, "data":STANDARD.encode(image), "notes":"PRIVATE"});
        let parse_pages =
            |pages: V| envelope(name, &p, json!({"revision":"42", "slide_images":pages}));
        let result = parse_pages(json!([page]));
        assert_eq!(result["kind"], "success");
        assert_eq!(result["data"]["revision"], "42");
        assert!(vesivo_core::vision::jpeg(s(&result["data"]["jpeg"])));
        assert_eq!(result["data"].as_object().unwrap().len(), 2);
        for invalid in [
            json!([]),
            json!([page, page]),
            json!([{(key):"wrong", "format":format, "data":page["data"]}]),
            json!([{(key):slide, "format":3, "data":page["data"]}]),
            json!([{(key):slide, "format":format, "data":"%bad"}]),
            json!([{(key):slide, "format":format, "data":STANDARD.encode(b"not an image")}]),
        ] {
            assert_eq!(parse_pages(invalid), stopped("protocol", false));
        }
    }
}

#[test]
fn vision_handles_only_images_bound_to_the_visible_original_message() {
    let parsed = |typ: &str, body: V, deleted: bool| {
        let mut m = raw();
        m["msg_type"] = json!(typ);
        m["body"]["content"] = json!(body.to_string());
        m["deleted"] = json!(deleted);
        envelope(
            "listMessages",
            &history(),
            json!({"items":[m],"has_more":false}),
        )["data"]["items"][0]
            .clone()
    };
    let photo = json!({"image_key":"img_v3_real","url":"untrusted","path":"hidden"});
    let m = parsed("image", photo.clone(), false);
    assert_eq!(m["imageKeys"], json!(["img_v3_real"]));
    assert!(m["text"].is_null() && !m.to_string().contains("untrusted"));
    assert!(parsed("image", photo, true)["imageKeys"].is_null());
    assert!(parsed("image", json!({"image_key":"img_../x"}), false)["imageKeys"].is_null());
    let post = json!({"zh_cn":{"content":[[{"tag":"text","text":"请看"},
        {"tag":"img","image_key":"img_first"},{"tag":"img","image_key":"img_hidden","visible":false}],
        [{"tag":"img","image_key":"img_second"}]]},
        "en_us":{"content":[[{"tag":"img","image_key":"img_other"}]]}});
    let m = parsed("post", post.clone(), false);
    assert_eq!(m["imageKeys"], json!(["img_first", "img_second"]));
    assert_eq!(m["richText"], "请看[图片]\n[图片]");
    assert!(parsed("interactive", post, false)["imageKeys"].is_null());
    let mut nodes = (0..9)
        .map(|n| json!({"tag":"img","image_key":format!("img_{n}")}))
        .collect::<Vec<_>>();
    let many = parsed("post", json!({"content":[nodes]}), false);
    assert_eq!(
        many["imageKeys"],
        json!((0..9).map(|n| format!("img_{n}")).collect::<Vec<_>>())
    );
    nodes.push(json!({"tag":"img","image_key":"invalid"}));
    assert_eq!(
        parsed("post", json!({"content":[nodes]}), false)["imageKeys"],
        json!([])
    );
}
fn raw() -> V {
    json!({"message_id":"om_test","chat_id":"oc_fixture","msg_type":"text","create_time":"1700000000123","update_time":1700000000456u64,"sender":{"id":"ou_peer","sender_type":"user","id_type":"open_id"},"body":{"content":json!({"text":"中文🙂"}).to_string()},"parent_id":"om_parent","root_id":"om_root","thread_id":"omt_test"})
}
fn send() -> V {
    json!({"chatId":"oc_fixture","messageId":"om_parent","text":"@/untrusted\n$() --as bot\n中文🙂","uuid":"operation_1"})
}
fn event() -> V {
    json!({"calendarId":"fixture@group.calendar.feishu.cn","summary":"合成会议","startTime":"2026-11-24T10:00:00+08:00","endTime":"2026-11-24T10:30:00+08:00","timeZone":"Asia/Shanghai","idempotencyKey":"00000000-0000-4000-8000-000000000000","eventId":"fixture_event_1","attendeeIds":["ou_peer"],"userId":"ou_owner"})
}

#[test]
fn envelope_rejects_raw_openapi_bot_malformed_and_nonzero_exit() {
    for (value, exit) in [
        (json!({"code":0,"data":{}}), 0),
        (json!({"ok":true,"identity":"bot","data":{}}), 0),
        (json!({"ok":true,"identity":"user","data":[]}), 0),
        (ok(raw()), 3),
    ] {
        let r = parse("sendText", &send(), value, "", exit);
        assert_eq!(r, stopped("protocol", true));
    }
    for (typ, sub, kind, uncertain) in [
        ("authentication", "expired_token", "auth", false),
        ("authorization", "missing_scope", "permission", false),
        ("api", "rate_limit", "rate_limit", false),
        ("api", "server_error", "business", true),
        ("api", "timeout", "business", true),
        ("api", "quota_exceeded", "business", false),
        ("network", "timeout", "network", true),
        ("internal", "storage", "process", true),
        ("validation", "invalid_argument", "validation", false),
        ("policy", "access_denied", "permission", true),
    ] {
        let err=json!({"ok":false,"error":{"type":typ,"subtype":sub,"retry_after_seconds":3,"missing_scopes":["im:chat:read","SECRET lower only"],"code":42,"message":"SECRET","hint":"SECRET"},"data":{"message_id":"om_untrusted"}}).to_string();
        let r = parse("sendText", &send(), V::Null, &err, 3);
        assert_eq!(
            r,
            json!({"ok":false,"kind":kind,"subtype":sub,"code":42,"retryAfterMs":3000,"missingScopes":["im:chat:read"],"resultUnknown":uncertain})
        );
        assert_eq!(
            parse("listMessages", &history(), V::Null, &err, 3)["resultUnknown"],
            false
        );
        let mut dry = send();
        dry["dryRun"] = json!(true);
        assert_eq!(
            parse("sendText", &dry, V::Null, &err, 3)["resultUnknown"],
            false
        );
    }
    let plan = cli("sendText", &send());
    assert_eq!(
        parse::handle("sendText", &send(), &plan, Err(Fault::Spawn)),
        stopped("process", false)
    );
    assert_eq!(
        parse::handle("sendText", &send(), &plan, Err(Fault::Interrupted)),
        stopped("unknown", true)
    );
}
#[test]
fn groups_users_and_mute_metadata_remain_distinct() {
    let p = json!({"chatType":"all","recent":true,"pageToken":"more"});
    let plan = cli("listChats", &p);
    assert_eq!(
        &plan.args[..7],
        [
            "api",
            "GET",
            "/open-apis/im/v1/chats",
            "--as",
            "user",
            "--format",
            "json"
        ]
    );
    assert_eq!(
        query(&plan),
        json!({"types":"p2p,group","page_size":50,"page_token":"more","sort_type":"ByActiveTimeDesc","user_id_type":"open_id"})
    );
    assert!(build::plan("listChats", &json!({"chatType":"all"})).is_none());
    let groups = json!({"chatType":"group","recent":true,"pageSize":30,"pageToken":"older"});
    assert_eq!(
        query(&cli("listChats", &groups)),
        json!({"types":"group","page_size":30,"page_token":"older","sort_type":"ByActiveTimeDesc","user_id_type":"open_id"})
    );
    let page = |p: &V, rows: V| {
        envelope(
            "listChats",
            p,
            json!({"items":rows,"has_more":true,"page_token":"next"}),
        )
    };
    let rows = json!([{"chat_id":"oc_group","chat_mode":"group"},{"chat_id":"oc_t","chat_mode":"topic"},{"chat_id":"oc_peer","chat_mode":"p2p","p2p_target_id":"ou_member","p2p_target_type":"user"}]);
    assert_eq!(
        page(&groups, json!([rows[0], rows[1]]))["data"]["items"],
        json!([{"chatId":"oc_group","chatType":"group","chatMode":"group"},{"chatId":"oc_t","chatType":"group","chatMode":"topic"}])
    );
    assert_eq!(
        page(&p, rows)["data"],
        json!({"items":[{"chatId":"oc_group","chatType":"group","chatMode":"group"},{"chatId":"oc_t","chatType":"group","chatMode":"topic"},{"chatId":"oc_peer","chatType":"p2p","chatMode":"p2p","p2pTargetId":"ou_member","p2pTargetType":"user"}],"hasMore":true,"nextPageToken":"next"})
    );
    assert_eq!(
        envelope("listChats", &p, json!({"items":[],"has_more":true}))["kind"],
        "protocol"
    );
    let direct = json!({"chatType":"p2p"});
    for mode in [
        json!(""),
        V::Null,
        json!("group"),
        json!("topic"),
        json!("bot"),
        json!(1),
    ] {
        assert_eq!(
            page(&direct, json!([{"chat_id":"oc_test","chat_mode":mode}]))["kind"],
            "protocol"
        );
    }
    let rows = json!([{"chat_id":"oc_a","chat_mode":"p2p"},{"chat_id":"oc_b","chat_mode":"p2p","p2p_target_type":"bot","p2p_target_id":"cli_other"},{"chat_id":"oc_c","chat_mode":"p2p","p2p_target_type":"future","p2p_target_id":"opaque"}]);
    let r = page(&direct, rows);
    assert!(r["data"]["items"][0].get("p2pTargetId").is_none());
    assert_eq!(r["data"]["items"][1]["p2pTargetType"], "bot");
    assert_eq!(r["data"]["items"][2]["p2pTargetType"], "future");
    let p = json!({"chatIds":["oc_a","oc_a","oc_b","oc_unknown","oc_bad"]});
    let plan = cli("groupMuteStatus", &p);
    assert_eq!(
        plan.args,
        [
            "api",
            "POST",
            "/open-apis/im/v1/chat_user_setting/batch_get_mute_status",
            "--as",
            "user",
            "--format",
            "json",
            "--data",
            "-"
        ]
    );
    assert_eq!(
        body(&plan),
        json!({"chat_ids":["oc_a","oc_b","oc_unknown","oc_bad"]})
    );
    let result = envelope(
        "groupMuteStatus",
        &p,
        json!({"items":[{"chat_id":"oc_a","is_muted":true},{"chat_id":"oc_b","is_muted":false},{"chat_id":"oc_bad","is_muted":false},{"chat_id":"oc_extra","is_muted":true}],"invalid_id_list":[{"id":"oc_bad"}]}),
    );
    assert_eq!(result["data"], json!({"oc_a":true,"oc_b":false}));
    assert_eq!(
        envelope(
            "groupMuteStatus",
            &p,
            json!({"items":[{"chat_id":"oc_b","is_muted":"false"}]})
        )["kind"],
        "protocol"
    );
    for ids in [json!(["ou_x"]), json!(vec!["oc_x"; 101])] {
        assert!(build::plan("groupMuteStatus", &json!({"chatIds":ids})).is_none());
    }
}
#[test]
fn read_status_is_user_only_bounded_and_keeps_unknown_ids_unknown() {
    let name = "messageReadStatus";
    let p = json!({"messageIds":["om_a","om_b","om_c","om_d"]});
    let plan = cli(name, &p);
    assert_eq!(
        plan.args,
        [
            "api",
            "POST",
            "/open-apis/im/v1/messages/read_status",
            "--as",
            "user",
            "--format",
            "json",
            "--data",
            "-"
        ]
    );
    assert_eq!(body(&plan), json!({"message_ids":p["messageIds"]}));
    assert!(!plan.write);
    let ids: Vec<_> = (0..51).map(|v| format!("om_{v}")).collect();
    assert!(build::plan(name, &json!({"messageIds":ids[..50]})).is_some());
    for ids in [
        json!([]),
        json!(["oc_x"]),
        json!(["om_x", "om_x"]),
        json!(ids),
    ] {
        assert!(build::plan(name, &json!({"messageIds":ids})).is_none());
    }
    let d = json!({"items":[{"message_id":"om_b","is_read":false},
        {"message_id":"om_a","is_read":true},{"message_id":"om_c","is_read":true},
        {"message_id":"om_extra","is_read":true}],"invalid_message_ids":["om_c"]});
    assert_eq!(
        envelope(name, &p, d)["data"],
        json!({"om_a":true,"om_b":false})
    );
    for items in [
        json!([{"message_id":"om_a","is_read":"true"}]),
        json!([{"message_id":"om_a","is_read":true},{"message_id":"om_a","is_read":false}]),
    ] {
        assert_eq!(
            envelope(name, &p, json!({"items":items}))["kind"],
            "protocol"
        );
    }
    assert_eq!(
        parse(
            name,
            &p,
            json!({"ok":true,"identity":"bot","data":{"items":[]}}),
            "",
            0
        )["kind"],
        "protocol"
    );
}
fn reaction_addition(dry: bool) -> V {
    json!({"messageId":"om_synthetic","userOpenId":"ou_me","emojiType":"OK_2-x","dryRun":dry})
}

#[test]
fn reaction_addition_is_one_fixed_user_write_without_identity_or_query_parameters() {
    let name = "addMessageReaction";
    let p = reaction_addition(false);
    let plan = cli(name, &p);
    assert!(plan.write && !plan.dry);
    assert_eq!(
        plan.args,
        [
            "api",
            "POST",
            "/open-apis/im/v1/messages/om_synthetic/reactions",
            "--as",
            "user",
            "--format",
            "json",
            "--data",
            "-"
        ]
    );
    assert_eq!(
        body(&plan),
        json!({"reaction_type":{"emoji_type":"OK_2-x"}})
    );
    for key in p.as_object().unwrap().keys() {
        let mut bad = p.clone();
        bad.as_object_mut().unwrap().remove(key);
        assert!(build::plan(name, &bad).is_none(), "{key}");
    }
    for (key, value) in [
        ("messageId", json!("om_../x")),
        ("messageId", json!(format!("om_{}", "a".repeat(158)))),
        ("userOpenId", json!("ou_")),
        ("userOpenId", json!(format!("ou_{}", "a".repeat(158)))),
        ("emojiType", json!("")),
        ("emojiType", json!("👍")),
        ("emojiType", json!("OK ")),
        ("emojiType", json!("a".repeat(65))),
        ("dryRun", json!("true")),
        ("dryRun", V::Null),
        ("params", json!({})),
    ] {
        let mut bad = p.clone();
        bad[key] = value;
        assert!(build::plan(name, &bad).is_none(), "{bad}");
    }
    let mut boundary = p;
    boundary["emojiType"] = json!("a".repeat(64));
    assert!(build::plan(name, &boundary).is_some());
    let scopes = json!({"scopes":["im:message.reactions:write_only"]});
    assert_eq!(cli("beginLogin", &scopes).args[5], scopes["scopes"][0]);
}

#[test]
fn reaction_addition_preview_requires_the_exact_user_request() {
    let name = "addMessageReaction";
    let p = reaction_addition(true);
    let plan = cli(name, &p);
    assert!(plan.write && plan.dry);
    let mut expected = cli(name, &reaction_addition(false));
    expected.args.push("--dry-run".into());
    assert_eq!(plan.args, expected.args);
    assert_eq!(body(&plan), body(&expected));
    let api = json!({"method":"POST","url":plan.args[2],"body":body(&plan)});
    let data = json!({"api":[api],"context":{"app_id":"cli_synthetic"}});
    let preview = |data: V| {
        parse(
            name,
            &p,
            json!({"ok":true,"identity":"user","dry_run":true,"data":data}),
            "",
            0,
        )
    };
    let mut raw = data.clone();
    raw["context"]["user_open_id"] = json!("ou_me");
    raw["diagnostic"] = json!("PRIVATE");
    assert_eq!(
        preview(raw),
        json!({"ok":true,"kind":"success","identity":"user","data":{"preview":data},"meta":{"dryRun":true}})
    );
    assert_eq!(envelope(name, &p, data), stopped("protocol", false));
    assert_eq!(
        preview(json!({"api":[api,api]})),
        stopped("protocol", false)
    );
    for (field, value) in [
        ("params", json!({"user_id_type":"open_id"})),
        ("method", json!("GET")),
        ("url", json!("/open-apis/im/v1/messages/om_other/reactions")),
        ("body", json!({"reaction_type":{"emoji_type":"OTHER"}})),
    ] {
        let mut bad = api.clone();
        bad[field] = value;
        assert_eq!(preview(json!({"api":[bad]})), stopped("protocol", false));
    }
}

#[test]
fn reaction_addition_verifies_the_owner_and_emoji_before_confirming_a_write() {
    let name = "addMessageReaction";
    let p = reaction_addition(false);
    let receipt = json!({"reaction_id":"ZCaCIjUBVVWSrm5L-3ZTw_xxx",
        "operator":{"operator_type":"user","operator_id":"ou_me"},
        "action_time":"1730000000123","reaction_type":{"emoji_type":"OK_2-x"},"other":"PRIVATE"});
    let expected = ok(
        json!({"messageId":"om_synthetic","emojiType":"OK_2-x","actionTimeMs":1730000000123u64}),
    );
    assert_eq!(envelope(name, &p, receipt.clone()), expected);
    let mut numeric = receipt.clone();
    numeric["action_time"] = json!(1730000000123u64);
    assert_eq!(envelope(name, &p, numeric), expected);
    for seconds in [json!("1798449759"), json!(1798449759)] {
        let mut raw = receipt.clone();
        raw["action_time"] = seconds;
        let result = envelope(name, &p, raw);
        assert_eq!(result["ok"], true);
        assert_eq!(result["data"]["actionTimeMs"], 1_798_449_759_000_u64);
        assert_eq!(result["data"]["actionTimeMaxMs"], 1_798_449_759_999_u64);
    }
    for (path, value) in [
        ("/reaction_id", V::Null),
        ("/reaction_id", json!("")),
        ("/reaction_id", json!("bad\nid")),
        ("/reaction_id", json!("x".repeat(4097))),
        ("/operator/operator_type", json!("app")),
        ("/operator/operator_id", json!("ou_other")),
        ("/action_time", json!("0")),
        ("/action_time", json!(-1)),
        ("/action_time", json!("1.5")),
        ("/action_time", json!(1798449759.5)),
        ("/action_time", json!("1798449759s")),
        ("/action_time", json!("9007199254740992")),
        ("/reaction_type/emoji_type", json!("ok_2-x")),
    ] {
        let mut bad = receipt.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert_eq!(envelope(name, &p, bad), stopped("protocol", true), "{path}");
    }
    let mut wrong_message = receipt.clone();
    wrong_message["message_id"] = json!("om_other");
    assert_eq!(envelope(name, &p, wrong_message), stopped("protocol", true));
    for raw in [
        json!({"ok":true,"identity":"bot","data":receipt}),
        json!({"ok":true,"identity":"user","dry_run":true,"data":receipt}),
        json!({"ok":true,"identity":"user","data":{}}),
    ] {
        assert_eq!(parse(name, &p, raw, "", 0), stopped("protocol", true));
    }
    assert_eq!(
        parse::handle(name, &p, &cli(name, &p), Err(Fault::Interrupted)),
        stopped("unknown", true)
    );
}

#[test]
fn reactions_are_one_fixed_read_only_batch_without_an_operator_or_emoji_filter() {
    let name = "messageReactions";
    let p = json!({"messageIds":["om_a","om_b"],"userOpenId":"ou_owner"});
    let plan = cli(name, &p);
    assert!(!plan.write && !plan.dry);
    assert_eq!(plan.timeout, Duration::from_secs(5));
    assert_eq!(
        &plan.args[..7],
        [
            "api",
            "POST",
            "/open-apis/im/v1/messages/reactions/batch_query",
            "--as",
            "user",
            "--format",
            "json"
        ]
    );
    assert_eq!(query(&plan), json!({"user_id_type":"open_id"}));
    assert_eq!(&plan.args[9..], ["--data", "-"]);
    assert_eq!(
        body(&plan),
        json!({"queries":[{"message_id":"om_a"},{"message_id":"om_b"}],"page_size_per_message":10})
    );
    let ids: Vec<_> = (0..21).map(|n| format!("om_{n}")).collect();
    assert!(build::plan(name, &json!({"messageIds":ids[..20],"userOpenId":"ou_a"})).is_some());
    for params in [
        json!({"messageIds":[],"userOpenId":"ou_owner"}),
        json!({"messageIds":ids,"userOpenId":"ou_owner"}),
        json!({"messageIds":["om_a","om_a"],"userOpenId":"ou_owner"}),
        json!({"messageIds":["oc_a"],"userOpenId":"ou_owner"}),
        json!({"messageIds":["om_a/.."],"userOpenId":"ou_owner"}),
        json!({"messageIds":["om_a"]}),
        json!({"messageIds":["om_a"],"userOpenId":"cli_app"}),
        json!({"messageIds":["om_a"],"userOpenId":"ou_owner","pageToken":"arbitrary"}),
        json!({"messageIds":["om_a"],"userOpenId":"ou_owner","pageTokens":null}),
        json!({"messageIds":["om_a"],"userOpenId":"ou_owner","pageTokens":{}}),
        json!({"messageIds":["om_a"],"userOpenId":"ou_owner","pageTokens":{"om_b":"b"}}),
        json!({"messageIds":["om_a"],"userOpenId":"ou_owner","pageTokens":{"om_a":"a","om_b":"b"}}),
        json!({"messageIds":["om_a","om_b"],"userOpenId":"ou_owner","pageTokens":{"om_b":"b"}}),
    ] {
        assert!(build::plan(name, &params).is_none(), "{params}");
    }
}

#[test]
fn reactions_normalize_second_and_millisecond_times_for_the_owner_only() {
    let p = json!({"messageIds":["om_a"],"userOpenId":"ou_me"});
    let at = 1_798_449_759_000_u64;
    for (time, expected, upper) in [
        (json!("1798449759"), at, Some(at + 999)),
        (json!(1798449759), at, Some(at + 999)),
        (json!("1798449759123"), at + 123, None),
        (json!(at + 123), at + 123, None),
        (json!(at), at, None),
    ] {
        let response = json!({
            "success_msg_reaction_details":[{"message_id":"om_a","has_more":false,
                "message_reaction_items":[
                    {"operator":{"operator_type":"user","operator_id":"ou_other"},
                     "action_time":"1798449758","emoji_type":"OK"},
                    {"operator":{"operator_type":"user","operator_id":"ou_me"},
                     "action_time":time,"emoji_type":"OK"}
                ]}],
            "success_msg_reaction_counts":[{"message_id":"om_a",
                "reaction_count":[{"reaction_type":"OK","count":"2"}]}]
        });
        let result = envelope("messageReactions", &p, response);
        let mine = result["data"]["om_a"].as_array().unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0]["emojiType"], "OK");
        assert_eq!(mine[0]["actionTimeMs"], expected, "{time}");
        assert_eq!(
            mine[0].get("actionTimeMaxMs"),
            upper.map(V::from).as_ref(),
            "{time}"
        );
    }
}

#[test]
fn reactions_keep_only_the_owners_emoji_and_time_for_complete_messages() {
    let name = "messageReactions";
    let p = json!({"messageIds":["om_a","om_b","om_empty","om_more","om_failed","om_missing","om_counts"],"userOpenId":"ou_me"});
    let mine = json!({"operator":{"operator_type":"user","operator_id":"ou_me"},"action_time":"1730000000123","emoji_type":"OK","reaction_id":"PRIVATE"});
    let other = json!({"operator":{"operator_type":"user","operator_id":"ou_other"},"action_time":"1730000000124","emoji_type":"LAUGH"});
    let app = json!({"operator":{"operator_type":"app","operator_id":"ou_me"},"action_time":"1730000000125","emoji_type":"SECRET"});
    let mut extra = mine.clone();
    extra["emoji_type"] = json!("Status_PrivateMessage");
    extra["action_time"] = json!(1730000000126_u64);
    let raw = json!({
        "success_msg_reaction_details":[
            {"message_id":"om_a","has_more":false,"message_reaction_items":[mine,other,extra]},
            {"message_id":"om_b","has_more":false,"message_reaction_items":[app,other]},
            {"message_id":"om_empty","has_more":false,"message_reaction_items":[]},
            {"message_id":"om_more","has_more":true,"page_token":"cursor","message_reaction_items":[mine,other]},
            {"message_id":"om_failed","has_more":false,"message_reaction_items":[mine]},
            {"message_id":"om_other","has_more":false,"message_reaction_items":[mine]}
        ],
        "success_msg_reaction_counts":[
            {"message_id":"om_a","reaction_count":[{"count":"1"},{"count":2}]},
            {"message_id":"om_counts","reaction_count":[{"count":"1"}]}
        ],
        "fail_msg_reaction_details":[{"message_id":"om_failed","fail_reason":"no_permission"}]
    });
    assert_eq!(
        envelope(name, &p, raw.clone()),
        ok(json!({
            "om_a":[{"emojiType":"OK","actionTimeMs":1730000000123_u64},
                    {"emojiType":"Status_PrivateMessage","actionTimeMs":1730000000126_u64}],
            "om_b":[], "om_empty":[],
            "om_more":{"items":[{"emojiType":"OK","actionTimeMs":1730000000123_u64}],
                       "count":2,"total":null,"nextPageToken":"cursor"}
        }))
    );
    assert_eq!(
        parse(
            name,
            &p,
            json!({"ok":true,"identity":"bot","data":raw}),
            "",
            0
        )["kind"],
        "protocol"
    );
    let err = json!({"ok":false,"error":{"type":"authorization","missing_scopes":["im:message.reactions:read"],"message":"SECRET"}});
    let failed = parse(name, &p, err, "", 1);
    assert_eq!(failed["kind"], "permission");
    assert_eq!(
        failed["missingScopes"],
        json!(["im:message.reactions:read"])
    );
    assert!(!failed.to_string().contains("SECRET") && failed.get("data").is_none());
}

#[test]
fn reactions_continue_only_with_each_messages_own_cursor_and_keep_page_counts() {
    let name = "messageReactions";
    let p = json!({"messageIds":["om_b","om_a","om_c"],"userOpenId":"ou_me",
        "pageTokens":{"om_a":"a/+==","om_b":"b-_","om_c":"c"}});
    let plan = cli(name, &p);
    assert!(!plan.write && !plan.dry);
    assert_eq!(
        body(&plan),
        json!({"queries":[
        {"message_id":"om_b","page_token":"b-_"},
        {"message_id":"om_a","page_token":"a/+=="},
        {"message_id":"om_c","page_token":"c"}
    ],"page_size_per_message":10})
    );
    let mine = json!({"operator":{"operator_type":"user","operator_id":"ou_me"},
        "action_time":"1730000000123","emoji_type":"OK","reaction_id":"PRIVATE"});
    let other = json!({"operator":{"operator_type":"user","operator_id":"ou_other"},
        "action_time":"1730000000124","emoji_type":"PRIVATE"});
    let data = json!({
        "success_msg_reaction_details":[
            {"message_id":"om_a","has_more":true,"page_token":"a_next","message_reaction_items":[mine,other]},
            {"message_id":"om_b","has_more":false,"message_reaction_items":[other]},
            {"message_id":"om_c","has_more":false,"message_reaction_items":[mine]}
        ],
        "success_msg_reaction_counts":[
            {"message_id":"om_a","reaction_count":[{"count":"10"},{"count":"4"}]},
            {"message_id":"om_b","reaction_count":[{"count":11}]}
        ]
    });
    let item = json!({"emojiType":"OK","actionTimeMs":1730000000123_u64});
    assert_eq!(
        envelope(name, &p, data),
        ok(json!({
            "om_a":{"items":[item],"count":2,"total":14,"nextPageToken":"a_next"},
            "om_b":{"items":[],"count":1,"total":11,"nextPageToken":null},
            "om_c":{"items":[item],"count":1,"total":null,"nextPageToken":null}
        }))
    );
}

#[test]
fn reactions_reject_invalid_tokens_and_inconsistent_pagination() {
    let name = "messageReactions";
    let p = json!({"messageIds":["om_a"],"userOpenId":"ou_me","pageTokens":{"om_a":"cursor"}});
    let item = json!({"operator":{"operator_type":"user","operator_id":"ou_me"},
        "action_time":"1730000000123","emoji_type":"OK"});
    let row = json!({"message_id":"om_a","has_more":true,"message_reaction_items":[item]});
    for bad in [
        V::Null,
        json!(false),
        json!(""),
        json!(" "),
        json!("a\nb"),
        json!("a".repeat(4097)),
    ] {
        let mut params = p.clone();
        params["pageTokens"]["om_a"] = bad.clone();
        assert!(build::plan(name, &params).is_none());
        let mut response = row.clone();
        response["page_token"] = bad;
        assert_eq!(
            envelope(name, &p, json!({"success_msg_reaction_details":[response]})),
            ok(json!({}))
        );
    }
    for bad in [
        row.clone(),
        json!({"message_id":"om_a","has_more":true,"page_token":"cursor","message_reaction_items":[item]}),
        json!({"message_id":"om_a","has_more":true,"page_token":"next","message_reaction_items":[]}),
        json!({"message_id":"om_a","has_more":false,"page_token":"next","message_reaction_items":[item]}),
    ] {
        assert_eq!(
            envelope(name, &p, json!({"success_msg_reaction_details":[bad]})),
            ok(json!({}))
        );
    }
    let mut next = row;
    next["page_token"] = json!("next");
    assert_eq!(
        envelope(
            name,
            &p,
            json!({"success_msg_reaction_details":[next],
       "fail_msg_reaction_details":[{"message_id":"om_a","fail_reason":"invalid_page_token"}]})
        ),
        ok(json!({}))
    );
    assert_eq!(
        envelope(
            name,
            &p,
            json!({"success_msg_reaction_details":[next],
       "success_msg_reaction_counts":[{"message_id":"om_a","reaction_count":[{"count":"1"}]}]})
        ),
        ok(json!({}))
    );
}

#[test]
fn reactions_never_turn_malformed_or_incomplete_results_into_empty_lists() {
    let p = json!({"messageIds":["om_a"],"userOpenId":"ou_me"});
    let read = |data| envelope("messageReactions", &p, data);
    let item = json!({"operator":{"operator_type":"user","operator_id":"ou_me"},"action_time":"1730000000123","emoji_type":"OK"});
    let row = json!({"message_id":"om_a","has_more":false,"message_reaction_items":[item]});
    for bad in [
        json!({"message_id":"om_a","has_more":false}),
        json!({"message_id":"om_a","message_reaction_items":[]}),
        json!({"message_id":"om_a","has_more":true,"message_reaction_items":[]}),
        json!({"message_id":"om_a","has_more":false,"page_token":"more","message_reaction_items":[]}),
        json!({"message_id":"om_a","has_more":false,"message_reaction_items":vec![item;11]}),
    ] {
        assert_eq!(
            read(json!({"success_msg_reaction_details":[bad]}))["data"],
            json!({})
        );
    }
    for (key, value) in [
        ("emoji_type", json!("")),
        ("emoji_type", json!("OK\nother")),
        ("emoji_type", json!("x".repeat(65))),
        ("action_time", json!("0")),
        ("action_time", json!(-1)),
        ("action_time", json!(1798449759.5)),
        ("action_time", json!("1798449759s")),
        ("action_time", json!("0001798449759")),
        ("action_time", json!("17984497590")),
        ("action_time", json!(179844975900_u64)),
        ("action_time", json!(1798449759000000_u64)),
        ("action_time", json!("9007199254740992")),
        ("operator", V::Null),
        (
            "operator",
            json!({"operator_type":"user","operator_id":"owner"}),
        ),
    ] {
        let mut bad = row.clone();
        bad["message_reaction_items"][0][key] = value;
        assert_eq!(
            read(json!({"success_msg_reaction_details":[bad]}))["data"],
            json!({})
        );
    }
    assert_eq!(
        read(json!({"success_msg_reaction_details":[row,row]}))["data"],
        json!({})
    );
    assert_eq!(
        read(
            json!({"success_msg_reaction_details":[row],"success_msg_reaction_counts":[
                {"message_id":"om_a","reaction_count":[{"count":"2"}]}
            ]})
        )["data"],
        json!({})
    );
    assert_eq!(
        read(json!({"success_msg_reaction_details":"invalid"}))["kind"],
        "protocol"
    );
}

#[test]
fn topic_chat_and_thread_mode_keep_distinct_metadata() {
    let page = envelope(
        "listChats",
        &json!({"chatType":"group","pageSize":10}),
        json!({
            "items":[{"chat_id":"oc_topic","chat_mode":"topic"},
                      {"chat_id":"oc_group","chat_mode":"group","group_message_type":"thread"}],
            "has_more":false
        }),
    );
    assert_eq!(
        page["data"]["items"],
        json!([
            {"chatId":"oc_topic","chatType":"group","chatMode":"topic"},
            {"chatId":"oc_group","chatType":"group","chatMode":"group","groupMessageType":"thread"}
        ])
    );
}

#[test]
fn thread_history_and_reply_use_bound_ids_and_never_fall_back_to_chat() {
    let mut p =
        json!({"chatId":"oc_fixture","threadId":"omt_test","pageSize":20,"pageToken":"next"});
    let plan = cli("listMessages", &p);
    assert_eq!(
        query(&plan),
        json!({"container_id_type":"thread","container_id":"omt_test","sort_type":"ByCreateTimeDesc","card_msg_content_type":"user_card_content","page_size":20,"page_token":"next"})
    );
    let page = |m: V| envelope("listMessages", &p, json!({"items":[m],"has_more":false}));
    assert_eq!(page(raw())["data"]["items"][0]["threadId"], "omt_test");
    for (key, value) in [
        ("chat_id", json!("oc_other")),
        ("chat_id", V::Null),
        ("thread_id", json!("omt_other")),
        ("thread_id", V::Null),
        ("thread_id", json!(123)),
    ] {
        let mut m = raw();
        m[key] = value;
        assert_eq!(page(m)["kind"], "protocol");
    }
    p["startTimeSec"] = json!(123);
    assert!(build::plan("listMessages", &p).is_none());
    let mut args = send();
    args["replyInThread"] = json!(true);
    args["threadId"] = json!("omt_test");
    let reply = cli("replyText", &args);
    assert_eq!(reply.args[2], "/open-apis/im/v1/messages/om_parent/reply");
    assert_eq!(body(&reply)["reply_in_thread"], true);
    assert!(body(&reply).get("thread_id").is_none());
    assert!(build::plan("sendText", &args).is_none());
    args["replyInThread"] = json!(false);
    assert!(build::plan("replyText", &args).is_none());
    args["replyInThread"] = json!(true);
    for bad in ["omt_", "oc_other", "omt_../other"] {
        args["threadId"] = json!(bad);
        assert!(build::plan("replyText", &args).is_none());
        assert!(
            build::plan(
                "listMessages",
                &json!({"chatId":"oc_fixture","threadId":bad,"pageSize":10})
            )
            .is_none()
        );
    }
}

#[test]
fn group_message_type_reads_only_the_matching_group_mode() {
    let name = "groupMessageType";
    let p = json!({"chatId":"oc_fixture"});
    let plan = cli(name, &p);
    assert!(!plan.write);
    assert_eq!(
        &plan.args[..5],
        [
            "api",
            "GET",
            "/open-apis/im/v1/chats/oc_fixture",
            "--as",
            "user"
        ]
    );
    for mode in ["thread", "chat"] {
        let response = envelope(
            name,
            &p,
            json!({"chat_mode":"group","group_message_type":mode,"description":"private"}),
        );
        assert_eq!(
            response["data"],
            json!({"chatId":"oc_fixture","groupMessageType":mode})
        );
    }
    for bad in [
        json!({"chat_mode":"topic","group_message_type":"thread"}),
        json!({"chat_mode":"group","group_message_type":"unsupported"}),
        json!({"chat_mode":"group","group_message_type":"chat","chat_id":"oc_other"}),
    ] {
        assert_eq!(envelope(name, &p, bad)["kind"], "protocol");
    }
    assert!(build::plan(name, &json!({"chatId":"oc_other/elsewhere"})).is_none());
}

#[test]
fn messages_preserve_milliseconds_parent_and_real_mentions_only() {
    let plan = cli("listMessages", &history());
    assert_eq!(
        &plan.args[..7],
        [
            "api",
            "GET",
            "/open-apis/im/v1/messages",
            "--as",
            "user",
            "--format",
            "json"
        ]
    );
    assert_eq!(
        query(&plan),
        json!({"container_id_type":"chat","container_id":"oc_fixture","start_time":"1700000000","end_time":"1700000010","sort_type":"ByCreateTimeAsc","card_msg_content_type":"user_card_content","page_size":1})
    );
    let reread = cli("getMessage", &json!({"messageId":"om_doc"}));
    assert_eq!(query(&reread)["card_msg_content_type"], "user_card_content");
    let page = |v: &V| {
        envelope(
            "listMessages",
            &history(),
            json!({"items":[v],"has_more":false}),
        )
    };
    let mut msg = raw();
    msg["mentions"] = json!([{"id_type":"open_id","id":"ou_self"},{"id_type":"open_id","id":"ou_self"},{"id_type":"user_id","id":"ou_other"},{"id_type":"open_id","id":"all"}]);
    assert_eq!(
        page(&msg)["data"]["items"][0],
        json!({"messageId":"om_test","chatId":"oc_fixture","msgType":"text","createTimeMs":1700000000123u64,"updateTimeMs":1700000000456u64,"sender":{"id":"ou_peer","type":"user","idType":"open_id"},"text":"中文🙂","parentId":"om_parent","rootId":"om_root","threadId":"omt_test","mentionOpenIds":["ou_self"],"mentionsAll":true})
    );
    for (key, v) in [
        ("chat_id", json!("oc_elsewhere")),
        ("create_time", json!("timestamp")),
        ("create_time", V::Null),
        ("create_time", json!("9007199254740992")),
        ("body", json!({"content":"{"})),
    ] {
        let mut invalid = raw();
        invalid[key] = v;
        assert_eq!(page(&invalid)["kind"], "protocol");
    }
    for typ in ["text", "image", "system"] {
        msg["msg_type"] = json!(typ);
        for invalid in [
            json!(42),
            json!("system"),
            json!([]),
            json!({"id":42,"sender_type":"system"}),
            json!({"id":"ou_x","sender_type":false}),
            json!({"id":null,"sender_type":"system"}),
            json!({"id":"","sender_type":null}),
        ] {
            msg["sender"] = invalid;
            assert_eq!(page(&msg)["kind"], "protocol");
        }
        for sender in [V::Null, json!({}), json!({"id":" ","sender_type":""})] {
            msg["sender"] = sender;
            if typ == "system" {
                assert_eq!(
                    page(&msg)["data"]["items"][0]["sender"],
                    json!({"id":null,"type":"system"})
                );
            } else {
                assert_eq!(page(&msg)["kind"], "protocol");
            }
        }
    }
}
fn read_mentions(kind: &str, content: V, mentions: V) -> V {
    let mut m = raw();
    m["msg_type"] = json!(kind);
    m["body"]["content"] = json!(content.to_string());
    m["mentions"] = mentions;
    envelope(
        "listMessages",
        &history(),
        json!({"items":[m],"has_more":false}),
    )["data"]["items"][0]
        .clone()
}

#[test]
fn feishu_paragraphs_keep_broadcast_proof_and_visible_link_boundaries() {
    let text = "<p>@_all</p><p>https://team.feishu.cn/wiki/Example123?from=from_copylink</p>";
    let msg = read_mentions("text", json!({"text":text}), json!([]));
    assert_eq!(msg["text"], text);
    assert_eq!(msg["mentionsAll"], true);
    assert_eq!(msg["unverifiedAll"], true);
    assert_eq!(
        msg["cloudLinks"],
        json!(["https://team.feishu.cn/wiki/Example123"])
    );
    let verified = read_mentions(
        "text",
        json!({"text":text}),
        json!([{"key":"@_all","id":"all"}]),
    );
    assert_eq!(verified["mentionsAll"], true);
    assert!(verified.get("unverifiedAll").is_none());
    let post = read_mentions(
        "post",
        json!({"content":[[{"tag":"text","text":text}]]}),
        json!([]),
    );
    assert_eq!(post["richText"], text);
    assert_eq!(post["cloudLinks"], msg["cloudLinks"]);
    assert!(post.get("mentionsAll").is_none());
    for literal in [
        "<p>@所有人</p>",
        "讨论 <p>@_all</p> 标签",
        "\u{60}<p>@_all</p>\u{60}",
        "<p>@_alliance</p>",
        "<p>https://team.feishu.cn/wiki/Abcd</p><p>Efgh</p>",
        "<p>https://team.feishu.cn/wiki/A<br>Bcdefgh</p>",
    ] {
        let m = read_mentions("text", json!({"text":literal}), json!([]));
        assert_eq!(m["text"], literal);
        assert!(m.get("mentionsAll").is_none(), "{m}");
        assert!(m.get("cloudLinks").is_none(), "{m}");
    }
}

#[test]
fn broadcasts_keep_real_mentions_separate_from_display_text() {
    let parse = read_mentions;
    for via in [
        json!({"key":"@_all","id":""}),
        json!({"key":"@_user_1","id":"all","id_type":"open_id"}),
    ] {
        let m = parse("text", json!({"text":"@_all 请确认"}), json!([via]));
        assert_eq!(m["mentionsAll"], true);
        assert!(m.get("mentionOpenIds").is_none());
        assert!(m.get("unverifiedAll").is_none());
    }
    for text in [
        "@_all，请确认",
        "@_all请确认",
        r#"<at user_id="all"></at>请确认"#,
    ] {
        let m = parse("text", json!({"text":text}), json!([]));
        assert_eq!(m["mentionsAll"], true, "{m}");
        assert_eq!(m["unverifiedAll"], true);
    }
    for text in [
        "@所有人 明天见",
        "@all 明天见",
        "a@_all",
        "@_alliance",
        "@_all_hands",
        "<at id=ou_else>所有人</at>",
    ] {
        let m = parse(
            "text",
            json!({"text":text}),
            json!([{"key":"@_user_1","id":"ou_else","name":"所有人"}]),
        );
        assert!(m.get("mentionsAll").is_none(), "{m}");
    }
    let body = json!({"zh_cn":{"content":[[{"tag":"at","user_id":"all","visible":false},
        {"tag":"text","text":"@_all 只是文字"}]]},"en_us":{"content":[[{"tag":"at","user_id":"all"}]]}});
    assert!(parse("post", body, json!([])).get("mentionsAll").is_none());
    let card = json!({"elements":[{"tag":"at","user_id":"all"}]});
    assert!(
        parse("interactive", card, json!([]))
            .get("mentionsAll")
            .is_none()
    );
}

#[test]
fn history_keeps_display_text_and_mention_keys_without_copying_card_actions() {
    let parse = |kind: &str, body: V, deleted: bool| {
        let mut m = raw();
        m["msg_type"] = json!(kind);
        m["body"]["content"] = json!(body.to_string());
        m["deleted"] = json!(deleted);
        m["mentions"] = json!([
            {"key":"@_user_2","id_type":"open_id","id":"ou_second","name":"小李","tenant_key":"secret"},
            {"key":"@_user_1","id_type":"user_id","id":"ou_fake","name":"小宋"},
            {"key":"@_user_3","id_type":"open_id","id":"ou_second","name":"小李"}
        ]);
        envelope(
            "listMessages",
            &history(),
            json!({"items":[m],"has_more":false}),
        )["data"]["items"][0]
            .clone()
    };
    let text = parse(
        "text",
        json!({"text":"@_user_1 **请确认** @_user_2"}),
        false,
    );
    assert_eq!(text["text"], "@_user_1 **请确认** @_user_2");
    assert_eq!(text["mentionOpenIds"], json!(["ou_second"]));
    assert_eq!(
        text["mentionRefs"][0],
        json!({"key":"@_user_2","openId":"ou_second","name":"小李"})
    );
    assert!(text["mentionRefs"][1]["openId"].is_null());
    assert_eq!(text["mentionRefs"][2]["key"], "@_user_3");
    let card = json!({"title":"审批","elements":[
        [{"tag":"text","text":"请"},{"tag":"at","user_id":"@_user_2","user_name":""},
        {"tag":"a","text":"确认","style":["bold"],"href":"secret"}],
        [{"tag":"button","text":"查看","value":"secret","url":"secret"}],
        [{"tag":"note","elements":[{"tag":"text","text":"附注"}]}]
    ]});
    let m = parse("interactive", card.clone(), false);
    assert_eq!(
        m["richText"],
        "<b>审批</b>\n请@_user_2<b>确认</b>\n【查看】\n附注"
    );
    assert!(m["text"].is_null() && !m.to_string().contains("secret"));
    let post = parse(
        "post",
        json!({"zh_cn":{"title":"日报","content":[
            [{"tag":"text","text":"进展","style":["italic","bold"]},{"tag":"at","user_id":"all"}],
            [{"tag":"md","text":"**明天**"}]
        ]}}),
        false,
    );
    assert_eq!(post["richText"], "<b>日报</b>\n<b>进展</b>@_all\n**明天**");
    assert_eq!(post["mentionsAll"], true);
    let blocks = parse(
        "interactive",
        json!({"header":{"title":{"tag":"plain_text","content":"提醒"}},
        "body":{"elements":[{"tag":"div","text":{"tag":"lark_md","content":"**今天**"}},
            {"tag":"column_set","columns":[{"tag":"column","elements":[{"tag":"markdown","content":"备注"}]}]},
            {"tag":"input","value":"secret"}]}}),
        false,
    );
    assert_eq!(blocks["richText"], "<b>提醒</b>\n**今天**\n备注");
    for empty in [
        parse("interactive", card, true),
        parse("post", json!({"unknown":"secret"}), false),
    ] {
        assert!(empty["richText"].is_null() && empty["mentionRefs"].is_null());
        assert_eq!(empty["messageId"], "om_test");
    }
    let mut broken = raw();
    broken["msg_type"] = json!("interactive");
    broken["body"]["content"] = json!("{");
    let page = envelope(
        "listMessages",
        &history(),
        json!({"items":[broken],"has_more":false}),
    );
    assert_eq!(page["data"]["items"][0]["messageId"], "om_test");
}

#[test]
fn recalled_text_is_metadata_only_and_does_not_block_the_message_page() {
    let mut query = history();
    query["pageSize"] = json!(2);
    let page = |msg: &V| {
        envelope(
            "listMessages",
            &query,
            json!({"items":[msg,raw()],"has_more":true,"page_token":"next"}),
        )
    };
    let mut recalled = raw();
    recalled["message_id"] = json!("om_recalled");
    recalled["deleted"] = json!(true);
    for content in [
        json!("recalled"),
        json!(""),
        json!(r#"{"text":"old text"}"#),
    ] {
        recalled["body"]["content"] = content;
        let result = page(&recalled);
        assert_eq!(result["ok"], true);
        assert_eq!(result["data"]["nextPageToken"], "next");
        let items = &result["data"]["items"];
        assert_eq!(items[0]["messageId"], "om_recalled");
        assert_eq!(items[0]["deleted"], true);
        assert!(items[0].get("text").is_none());
        assert_eq!(items[1]["text"], "中文🙂");
    }
    recalled["body"]["content"] = json!("invalid");
    for deleted in [json!(false), json!("true"), V::Null] {
        recalled["deleted"] = deleted;
        assert_eq!(page(&recalled)["kind"], "protocol");
    }
    recalled["deleted"] = json!(true);
    recalled["chat_id"] = json!("oc_elsewhere");
    assert_eq!(page(&recalled)["kind"], "protocol");
}

#[test]
fn full_length_replies_round_trip_through_cli_stdin_and_readback() {
    for name in ["sendText", "replyText"] {
        for ch in ["字", "𠀀"] {
            let mut p = send();
            let marker = "\n\n（由 Vesivo 代回复）";
            let text = ch.repeat(4000);
            p["text"] = json!(format!("{text}{marker}"));
            let plan = cli(name, &p);
            let content = body(&plan)["content"].clone();
            assert_eq!(
                serde_json::from_str::<V>(s(&content)).unwrap()["text"],
                p["text"]
            );
            let mut msg = raw();
            msg["body"]["content"] = content;
            assert_eq!(
                envelope(name, &p, msg.clone())["data"]["message"]["text"],
                p["text"]
            );
            let read = envelope(
                "getMessage",
                &json!({"messageId":"om_test"}),
                json!({"items":[msg]}),
            );
            assert_eq!(read["data"]["message"]["text"], p["text"]);
            for bad in [format!("{text}字"), format!("{text}{marker}{marker}")] {
                p["text"] = json!(bad);
                assert!(build::plan(name, &p).is_none());
            }
        }
    }
}

#[test]
fn writes_are_fixed_user_commands_with_unmodified_stdin_and_verified_receipts() {
    for name in ["sendText", "replyText"] {
        let p = send();
        let plan = cli(name, &p);
        assert_eq!(&plan.args[3..7], ["--as", "user", "--format", "json"]);
        assert_eq!(&plan.args[plan.args.len() - 2..], ["--data", "-"]);
        assert!(!plan.args.iter().any(|s| s == &p["text"]));
        assert_eq!(
            serde_json::from_str::<V>(s(&body(&plan)["content"])).unwrap()["text"],
            p["text"]
        );
        if name == "replyText" {
            assert_eq!(body(&plan)["reply_in_thread"], false);
        }
        assert_eq!(envelope(name, &p, raw())["ok"], true);
        let receipt = envelope(name, &p, json!({"message_id":"om_receipt"}));
        assert_eq!(
            receipt,
            json!({"ok":false,"kind":"protocol","resultUnknown":true,"platformMessageId":"om_receipt"})
        );
        assert!(
            envelope(name, &p, json!({"message_id":"om_a/../../bad"}))
                .get("platformMessageId")
                .is_none()
        );
    }
    let mut p = send();
    p["dryRun"] = json!(true);
    assert_eq!(envelope("sendText", &p, raw())["kind"], "protocol");
    assert_eq!(
        parse(
            "sendText",
            &p,
            json!({"ok":true,"identity":"user","dry_run":true,"data":{"preview":true}}),
            "",
            0
        )["meta"]["dryRun"],
        true
    );
    for (name, key, bad) in [
        ("sendText", "chatId", json!("oc_a/../x")),
        ("sendText", "uuid", json!("x".repeat(51))),
        ("replyText", "replyInThread", json!(true)),
        ("getMessage", "messageId", json!("../x")),
    ] {
        let mut unsafe_p = send();
        unsafe_p[key] = bad;
        assert!(build::plan(name, &unsafe_p).is_none());
    }
    assert!(build::plan("api", &json!({"path":"/untrusted","method":"POST"})).is_none());
}

#[test]
fn oauth_parsing_is_separate_from_api_and_never_passes_through_diagnostics() {
    let scopes = json!([
        "im:chat:read",
        "im:message",
        "im:message.p2p_msg:get_as_user",
        "im:message.group_msg:get_as_user",
        "im:message.reactions:read"
    ]);
    let p = json!({"scopes":scopes});
    assert_eq!(
        cli("beginLogin", &p).args,
        [
            "auth",
            "login",
            "--no-wait",
            "--json",
            "--scope",
            "im:chat:read im:message im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user im:message.reactions:read"
        ]
    );
    assert!(build::plan("beginLogin", &json!({"scopes":["im:message --as bot"]})).is_none());
    let mut raw = json!({"device_code":"synthetic","expires_in":600,"verification_url":"https://accounts.feishu.cn/oauth/v1/authorize?user_code=test","hint":"arbitrary SECRET command"});
    let pending = parse("beginLogin", &p, raw.clone(), "", 0);
    assert_eq!(pending["type"], "pending");
    assert!(!pending.to_string().contains("SECRET"));
    assert_eq!(
        parse("listMessages", &history(), raw.clone(), "", 0)["kind"],
        "protocol"
    );
    for bad in [
        "http://open.feishu.cn/page/cli",
        "https://open.feishu.cn.evil.invalid/page/cli",
        "https://user:pass@open.feishu.cn/page/cli",
        "https://open.feishu.cn/page/cli#redirect",
        "https://open.feishu.cn:8443/page/cli",
        "https://open.feishu.cn/unrelated",
        "file:///tmp/config",
        "javascript:alert(1)",
    ] {
        raw["verification_url"] = json!(bad);
        assert_eq!(
            parse("beginLogin", &p, raw.clone(), "", 0)["kind"],
            "permission"
        );
    }
    let p = json!({"deviceCode":"synthetic"});
    assert_eq!(
        cli("completeLogin", &p).args,
        ["auth", "login", "--device-code", "synthetic", "--json"]
    );
    let complete = json!({"event":"authorization_complete","user_open_id":"ou_owner","user_name":"本人","granted":scopes,"missing":["wiki:node:read"],"refresh_token_issued":true});
    let r = parse("completeLogin", &p, complete.clone(), "", 3);
    assert_eq!(r["type"], "complete");
    assert_eq!(r["granted"], scopes);
    assert_eq!(r["missing"], json!(["wiki:node:read"]));
    assert_eq!(r["refreshIssued"], true);
    assert_eq!(
        parse("completeLogin", &p, complete.clone(), "", 1)["ok"],
        false
    );
    for (key, v) in [
        ("user_open_id", json!("bot")),
        ("granted", json!("im:chat:read")),
        ("granted", json!(["bad scope"])),
        ("missing", json!([null])),
    ] {
        let mut bad = complete.clone();
        bad[key] = v;
        assert_eq!(parse("completeLogin", &p, bad, "", 3)["ok"], false);
    }
    for (typ, sub, kind) in [
        ("network", "network_timeout", "network"),
        ("authentication", "token_expired", "expired"),
        ("policy", "access_denied", "permission"),
        ("internal", "storage", "storage"),
        ("authentication", "dpop_key_missing", "auth"),
        ("authentication", "dpop_required", "auth"),
    ] {
        let stderr = format!(
            "progress\n{}\n",
            json!({"ok":false,"error":{"type":typ,"subtype":sub,"message":"SECRET"}})
        );
        let r = parse("completeLogin", &p, V::Null, &stderr, 3);
        assert_eq!(r["kind"], kind);
        assert_eq!(r["subtype"], sub);
        assert!(!r.to_string().contains("SECRET"));
    }
}
#[test]
fn device_grant_reports_bearer_only_for_the_pinned_cli_token_endpoint_error() {
    let p = json!({"deviceCode":"synthetic"});
    for (message, bearer) in [
        (
            r#"Token Endpoint returned "Bearer" token_type for a DPoP request"#,
            true,
        ),
        (
            r#"Token Endpoint returned "bearer" token_type for a DPoP request"#,
            true,
        ),
        (
            r#"Token Endpoint returned "" token_type for a DPoP request"#,
            false,
        ),
        (
            "this profile requires DPoP but the stored access token is Bearer",
            false,
        ),
        ("SECRET Bearer", false),
    ] {
        let error = json!({"ok":false,"error":{"type":"authentication","subtype":"dpop_required",
            "message":message,"hint":"SECRET","request_url":"https://invalid.test/SECRET"}});
        let stderr = format!(
            "[lark-cli] [WARN] SECRET\n{}\n",
            serde_json::to_string_pretty(&error).unwrap()
        );
        let result = parse("completeLogin", &p, V::Null, &stderr, 3);
        assert_eq!(result["kind"], "auth");
        assert_eq!(result["subtype"], "dpop_required");
        assert_eq!(result["reason"] == "bearer_issued", bearer);
        assert!(!result.to_string().contains("SECRET"));
        let start = parse(
            "beginLogin",
            &json!({"scopes":["im:chat:read"]}),
            V::Null,
            &stderr,
            3,
        );
        assert!(start.get("reason").is_none());
    }
}
#[test]
fn status_extracts_missing_dpop_from_unavailable_identity_without_forwarding_diagnostics() {
    let mut raw = json!({"appId":"cli_app","brand":"feishu","tokenType":"DPoP","dpopKeyStatus":"missing",
        "identities":{"user":{"available":false,"status":"missing","message":"SECRET","hint":"SECRET"}}});
    let status = parse("authStatus", &json!({}), raw.clone(), "", 0);
    assert_eq!(
        status,
        json!({"ok":false,"kind":"auth","subtype":"dpop_key_unavailable"})
    );
    raw["identities"]["user"]["error"] =
        json!({"type":"authentication","subtype":"dpop_binding_mismatch","message":"SECRET"});
    let status = parse("authStatus", &json!({}), raw.clone(), "", 0);
    assert_eq!(status["subtype"], "dpop_binding_mismatch");
    assert!(!status.to_string().contains("SECRET"));
    raw["identities"]["user"] = json!({"available":true,"openId":"ou_self","status":"ready"});
    raw["dpopMode"] = json!("preferred");
    assert_eq!(
        parse("authStatus", &json!({}), raw, "", 0)["subtype"],
        "dpop_mode"
    );
}
#[test]
fn preferred_accepts_only_the_local_profiles_explicit_status_without_contradictory_keys() {
    assert_eq!(
        cli("preferDpop", &json!({})).args,
        ["config", "set", "dpop", "preferred"]
    );
    assert_eq!(
        cli("requireDpop", &json!({})).args,
        ["config", "set", "dpop", "required"]
    );
    let p = json!({"preferred":true});
    let raw = json!({"appId":"cli_app","brand":"feishu","credentialSource":"local",
        "tokenType":"Bearer","dpopMode":"preferred","identities":{"user":{
            "available":true,"openId":"ou_self","status":"ready","scope":"im:chat:read im:message",
            "expiresAt":"2026-12-27T13:17:00+08:00","accessToken":"SECRET","refreshToken":"SECRET"}}});
    let result = parse("authStatus", &p, raw.clone(), "", 0);
    assert_eq!(result["data"]["tokenType"], "Bearer");
    assert!(result["data"].get("dpopKeyStatus").is_none());
    assert!(!result.to_string().contains("SECRET"));
    assert_eq!(
        parse("authStatus", &json!({}), raw.clone(), "", 0)["subtype"],
        "dpop_mode"
    );
    for (key, v) in [
        ("dpopMode", json!("required")),
        ("dpopMode", json!("disabled")),
        ("dpopMode", V::Null),
        ("credentialSource", json!("injected")),
        ("dpopKeyStatus", json!("missing")),
        ("dpopKeyProvider", json!("software-file")),
        ("dpopKeySecurityLevel", json!("L3")),
    ] {
        let mut bad = raw.clone();
        bad[key] = v;
        assert_eq!(parse("authStatus", &p, bad, "", 0)["ok"], false, "{key}");
    }
    for (key, v) in [
        ("status", json!("needs_refresh")),
        ("expiresAt", V::Null),
        ("expiresAt", json!("invalid")),
        ("refreshExpiresAt", json!("invalid")),
    ] {
        let mut bad = raw.clone();
        bad["identities"]["user"][key] = v;
        assert_eq!(parse("authStatus", &p, bad, "", 0)["ok"], false, "{key}");
    }
    let mut bound = raw;
    bound["tokenType"] = json!("DPoP");
    bound["dpopKeyStatus"] = json!("available");
    assert_eq!(
        parse("authStatus", &p, bound, "", 0)["data"]["tokenType"],
        "DPoP"
    );
}
#[test]
fn status_and_identity_discard_tokens_and_unrequested_profile_data() {
    let raw = json!({"appId":"cli_app","brand":"feishu","identities":{"user":{"available":true,"status":"ready","openId":"ou_self","scope":"im:chat:read im:message","refreshExpiresAt":"2026-12-01T00:00:00Z","accessToken":"SECRET"}},"tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3"});
    let status = parse("authStatus", &json!({}), raw, "", 0);
    assert_eq!(status["data"]["userOpenId"], "ou_self");
    assert_eq!(status["data"]["refreshTokenPresent"], true);
    assert_eq!(
        status["data"]["scopes"],
        json!(["im:chat:read", "im:message"])
    );
    assert!(!status.to_string().contains("SECRET"));
    let user = envelope(
        "userInfo",
        &json!({}),
        json!({"open_id":"ou_self","tenant_key":"test","name":"本人","email":"SECRET"}),
    );
    assert_eq!(
        user,
        ok(json!({"userOpenId":"ou_self","tenantId":"test","displayName":"本人"}))
    );
    assert_eq!(
        envelope("userInfo", &json!({}), json!({"open_id":"ou_self"}))["kind"],
        "protocol"
    );
    let config = cli(
        "configInit",
        &json!({"appId":"cli_test","appSecret":"SECRET"}),
    );
    assert!(!config.args.join(" ").contains("SECRET"));
    assert_eq!(&*config.input, b"SECRET\n");
}
#[test]
fn fixed_docx_wiki_and_calendar_commands_have_no_shortcut_enrichment() {
    let p = json!({"documentId":"doc_fixture000","nodeToken":"wikiNodeFixture01","sourceUrl":"https://fixture.feishu.cn/wiki/wikiNodeFixture01"});
    assert!(build::plan("documentMeta", &json!({"documentId":"../secret"})).is_none());
    assert!(cli("documentBody", &p).args[2].ends_with("/doc_fixture000/raw_content"));
    assert_eq!(
        query(&cli("resolveWiki", &p)),
        json!({"token":p["nodeToken"]})
    );
    let node = json!({"node_token":"wikiNodeFixture01","obj_token":"doc_fixture000","obj_type":"docx","node_type":"shortcut","title":"Doc"});
    for (key, x, kind) in [
        ("node_token", "differentWikiNode01", "protocol"),
        ("obj_type", "sheet", "unsupported"),
        ("obj_token", "../escape", "protocol"),
        ("node_type", "other", "protocol"),
    ] {
        let mut bad = node.clone();
        bad[key] = json!(x);
        assert_eq!(
            envelope("resolveWiki", &p, json!({"node":bad}))["kind"],
            kind
        );
    }
    assert_eq!(
        envelope("resolveWiki", &p, json!({"node":node}))["data"]["sourceUrl"],
        p["sourceUrl"]
    );
    assert_eq!(
        envelope("documentBody", &p, json!({"content":"x".repeat(24001)}))["kind"],
        "unsupported"
    );
    let p = event();
    assert_eq!(
        cli("getCalendar", &p).args,
        [
            "api",
            "GET",
            "/open-apis/calendar/v4/calendars/fixture%40group.calendar.feishu.cn",
            "--as",
            "user",
            "--format",
            "json"
        ]
    );
    let flat = json!({"calendar_id":p["calendarId"],"type":"primary","role":"owner","description":"SECRET"});
    assert_eq!(
        envelope("getCalendar", &p, flat.clone()),
        ok(json!({"calendarId":p["calendarId"],"type":"primary","role":"owner"}))
    );
    assert_eq!(
        envelope("getCalendar", &p, json!({"calendar":flat}))["kind"],
        "protocol"
    );
    let create = cli("createEvent", &p);
    assert_eq!(query(&create)["idempotency_key"], p["idempotencyKey"]);
    assert_eq!(body(&create)["need_notification"], false);
    assert_eq!(body(&create)["attendee_ability"], "none");
    let invite = cli("inviteAttendees", &p);
    assert_eq!(
        body(&invite),
        json!({"attendees":[{"type":"user","user_id":"ou_peer"}],"need_notification":true})
    );
    assert_eq!(
        envelope("createEvent", &p, json!({})),
        stopped("protocol", true)
    );
    let mut bad = p;
    bad["attendeeIds"] = json!(["oc_group"]);
    assert!(build::plan("inviteAttendees", &bad).is_none());
}
#[test]
fn empty_availability_requires_exact_shape_and_verified_owner_primary() {
    let mut p = event();
    let shapes = [
        json!({}),
        json!({"freebusy_lists":[]}),
        json!({"freebusy_lists":[{"user_id":"ou_owner"}]}),
    ];
    for data in &shapes {
        assert_eq!(envelope("freeBusy", &p, data.clone())["kind"], "protocol");
    }
    p["verifiedOwnerPrimary"] = json!(true);
    for data in &shapes {
        let r = envelope("freeBusy", &p, data.clone());
        assert_eq!(r["data"]["busy"], json!([]));
        assert_eq!(r["data"]["source"], "empty_success");
    }
    for data in [
        json!({"freebusy_lists":null}),
        json!({"freebusy_lists":[],"extra":true}),
        json!({"freebusy_lists":[{"user_id":"ou_else"}]}),
        json!({"freebusy_lists":[{"user_id":"ou_owner","extra":true}]}),
    ] {
        assert_eq!(envelope("freeBusy", &p, data)["kind"], "protocol");
    }
}
#[test]
fn a_selected_app_uses_one_private_home_for_credentials_downloads_and_logs() {
    let root = Path::new("/synthetic/root");
    let id = uuid::Uuid::new_v4();
    let dir = vesivo_core::feishu_directory(root, Some(id));
    assert_eq!(dir, root.join(format!("external/v1/feishu/app-{id}")));
    let cmd = environment(root, Path::new("/synthetic/lark-cli"), &dir);
    assert_eq!(cmd.get_current_dir(), Some(dir.join("cwd").as_path()));
    let env: std::collections::HashMap<_, _> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_str().unwrap(), Path::new(v.unwrap())))
        .collect();
    for (key, sub) in [
        ("HOME", "home"),
        #[cfg(windows)]
        ("USERPROFILE", "home"),
        #[cfg(windows)]
        ("APPDATA", "config"),
        #[cfg(windows)]
        ("LARKSUITE_CLI_DATA_DIR", "data"),
        ("TMPDIR", "tmp"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("LARKSUITE_CLI_CONFIG_DIR", "config"),
        ("LARKSUITE_CLI_LOG_DIR", "logs"),
    ] {
        assert_eq!(env[key], dir.join(sub));
    }
    #[cfg(windows)]
    {
        assert_eq!(
            env["LOCALAPPDATA"],
            vesivo_core::feishu_directory(root, None).join("cache")
        );
        assert_eq!(env["PATH"], vesivo_core::windows_job::system_dir().unwrap());
        assert!(env.get("LARKSUITE_CLI_PROFILE").is_none());
        assert!(env.get("FEISHU_APP_ID").is_none());
    }
}

#[cfg(unix)]
#[test]
fn child_isolation_input_bounds_and_cancellation() {
    let env = environment(
        Path::new("/synthetic/root"),
        Path::new("/synthetic/lark-cli"),
        Path::new("/synthetic/root/external/v1/feishu"),
    );
    let keys: std::collections::HashMap<_, _> = env
        .get_envs()
        .map(|(k, v)| (k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
        .collect();
    assert_eq!(keys["HOME"], "/synthetic/root/external/v1/feishu/home");
    assert_eq!(keys["PATH"], "/usr/bin:/bin");
    assert_eq!(
        keys["LARKSUITE_CLI_CONFIG_DIR"],
        "/synthetic/root/external/v1/feishu/config"
    );
    assert!(
        !keys.contains_key("LARKSUITE_CLI_PROFILE")
            && !keys.contains_key("FEISHU_APP_ID")
            && !keys.contains_key("OPENCLAW_HOME")
    );
    // These test-only commands take no file operands and no user-supplied
    // input. The production entrypoint accepts only a signed managed CLI.
    let mut p = cli("authStatus", &json!({}));
    p.args.clear();
    p.input = Zeroizing::new("中文🙂\n$() --as bot".repeat(5000).into_bytes());
    let out = run(Command::new("/bin/cat"), &p, &|| false).ok().unwrap();
    assert_eq!(out.exit, Some(0));
    assert_eq!(out.stdout, p.input);
    p.cap = 1024;
    assert!(matches!(
        run(Command::new("/bin/cat"), &p, &|| false),
        Err(Fault::Interrupted)
    ));
    p.input.clear();
    p.args.push("5".into());
    p.timeout = Duration::from_millis(40);
    let t = Instant::now();
    assert!(matches!(
        run(Command::new("/bin/sleep"), &p, &|| false),
        Err(Fault::Interrupted)
    ));
    assert!(t.elapsed() < Duration::from_secs(2));
    p.timeout = Duration::from_secs(8);
    let started = Instant::now();
    assert!(matches!(
        run(Command::new("/bin/sleep"), &p, &|| started.elapsed()
            > Duration::from_millis(30)),
        Err(Fault::Interrupted)
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn cloud_references_follow_visible_links_only() {
    let url = "https://team.feishu.cn/docx/DocToken01";
    let bad = "https://team.feishu.cn/docx/HiddenToken";
    let p = json!({"messageId":"om_fixture"});
    for (typ, body) in [
        ("text", json!({"text":format!("阅读 {url}?from=copy")})),
        (
            "post",
            json!({"post":{"zh_cn":{"content":[[{"tag":"a","text":"提案","href":url}]]},"en_us":{"content":[[{"tag":"a","text":"X","href":bad}]]}}}),
        ),
        (
            "interactive",
            json!({"body":{"elements":[{"tag":"button","text":{"content":"阅读","tag":"plain_text"},"behaviors":[{"type":"open_url","default_url":url},{"type":"callback","value":{"url":bad}}]},{"tag":"a","visible":false,"href":bad}]}}),
        ),
    ] {
        let msg = json!({"message_id":p["messageId"],"chat_id":"oc_fixture","create_time":"1754000123000","msg_type":typ,
            "sender":{"sender_type":"user","id":"ou_fixture"},"body":{"content":body.to_string()}});
        let r = envelope("getMessage", &p, json!({"items":[msg]}));
        assert_eq!(
            r["data"]["message"]["cloudLinks"],
            json!([url]),
            "{typ} {r}"
        );
        assert!(!r.to_string().contains(bad));
    }
}

#[test]
fn cloud_links_use_the_selected_range_instead_of_the_display_label() {
    let book = "https://fixture.feishu.cn/sheets/BookFixture01";
    let selected = format!("{book}?sheet=tab1&range=A1:B2");
    let expected = format!("{book}?range=A1%3AB2&sheet=tab1");
    let p = json!({"messageId":"om_fixture"});
    for (typ, body) in [
        (
            "post",
            json!({"content":[[{"tag":"a","text":book,"href":selected}]]}),
        ),
        (
            "interactive",
            json!({"elements":[{"tag":"button","text":{"tag":"plain_text","content":book},
            "behaviors":[{"type":"open_url","default_url":selected},{"type":"open_url","default_url":book,"visible":false}]}]}),
        ),
        (
            "interactive",
            json!({"elements":[{"tag":"markdown","content":format!("[{book}]({selected})")}]}),
        ),
        (
            "interactive",
            json!({"elements":[{"tag":"markdown","content":format!("[[预算] {book}]({selected})")}]}),
        ),
        (
            "interactive",
            json!({"header":{"title":{"tag":"plain_text","content":book}},
            "card_link":{"url":selected}}),
        ),
    ] {
        let msg = json!({"message_id":p["messageId"],"chat_id":"oc_fixture","create_time":"1754000123000","msg_type":typ,
            "sender":{"sender_type":"user","id":"ou_fixture"},"body":{"content":body.to_string()}});
        let r = envelope("getMessage", &p, json!({"items":[msg]}));
        let message = &r["data"]["message"];
        assert!(s(&message["richText"]).contains(book));
        assert_eq!(message["cloudLinks"], json!([expected]), "{typ} {message}");
    }
}

#[test]
fn cloud_links_join_split_inline_text_without_losing_sheet_or_range() {
    let book = "https://fixture.feishu.cn/sheets/BookFixture01";
    let selected = format!("{book}?sheet=tab1&range=A1:B2");
    let expected = format!("{book}?range=A1%3AB2&sheet=tab1");
    let p = json!({"messageId":"om_fixture"});
    for split in 1..selected.len() {
        let (start, end) = selected.split_at(split);
        let body = json!({"content":[[
            {"tag":"text","text":start},
            {"tag":"text","text":"https://fixture.feishu.cn/docx/HiddenToken","visible":false},
            {"tag":"text","text":end,"style":["bold"]}
        ]]});
        let msg = json!({"message_id":p["messageId"],"chat_id":"oc_fixture","create_time":"1754000123000","msg_type":"post",
            "sender":{"sender_type":"user","id":"ou_fixture"},"body":{"content":body.to_string()}});
        let r = envelope("getMessage", &p, json!({"items":[msg]}));
        let message = &r["data"]["message"];
        assert_eq!(message["richText"], format!("{start}<b>{end}</b>"));
        assert_eq!(
            message["cloudLinks"],
            json!([expected]),
            "split {split}: {message}"
        );
    }
}

#[test]
fn cloud_links_keep_visible_text_and_drop_unusable_targets_and_hidden_fields() {
    let url = "https://team.feishu.cn/docx/DocToken01";
    let other = "https://team.feishu.cn/docx/OtherToken";
    let p = json!({"messageId":"om_fixture"});
    for (typ, body) in [
        (
            "post",
            json!({"content":[[{"tag":"text","text":url},
            {"tag":"a","text":other,"href":"https://example.org/"},
            {"tag":"text","text":other,"visible":false}]]}),
        ),
        (
            "interactive",
            json!({"body":{"elements":[{"tag":"div","text":{"tag":"plain_text","content":url}},
            {"tag":"button","text":{"tag":"plain_text","content":other},"value":{"url":other}}]},
            "summary":other}),
        ),
        (
            "interactive",
            json!({"summary":{"tag":"plain_text","content":url}}),
        ),
        (
            "post",
            json!({"title":url,"content":[[{"tag":"text","text":"说明"}]]}),
        ),
    ] {
        let msg = json!({"message_id":p["messageId"],"chat_id":"oc_fixture","create_time":"1754000123000","msg_type":typ,
            "sender":{"sender_type":"user","id":"ou_fixture"},"body":{"content":body.to_string()}});
        let r = envelope("getMessage", &p, json!({"items":[msg]}));
        assert_eq!(
            r["data"]["message"]["cloudLinks"],
            json!([url]),
            "{typ} {r}"
        );
    }
}
