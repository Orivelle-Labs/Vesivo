use super::*;
use uuid::Uuid;

fn run(root: &Path, request: V) -> Result<V> {
    feishu_profile_operation(root, &request, |_| panic!("unexpected credential removal"))
}

#[test]
fn service_accepts_only_fixed_requests_and_canonical_non_nil_slots() {
    let (root, h, _me) = fixture();
    h.write(&config());
    let original = fs::read(&h.config).unwrap();
    for invalid in [
        V::Null,
        json!(["clear"]),
        json!({}),
        json!({"operation":"unknown"}),
        json!({"operation":{"reset":null}}),
        json!({"operation":"readConfig","path":"config.json"}),
        json!({"operation":"reset","command":"anything"}),
        json!({"operation":"clear","slot":Uuid::new_v4()}),
        json!({"operation":"reset","slot":Uuid::new_v4()}),
        json!({"operation":"discardSlot"}),
        json!({"operation":"createSlot","slot":null}),
        json!({"operation":"readConfig","slot":false}),
        json!({"operation":"probe","slot":"../"}),
        json!({"operation":"discardSlot","slot":Uuid::nil()}),
        json!({"operation":"createSlot","slot":"00000000-0000-4000-8000-AABBCCDDEEFF"}),
        json!({"operation":"createSlot","slot":"00000000000040008000aabbccddeeff"}),
    ] {
        assert_eq!(run(&root.0, invalid).unwrap_err().kind, "validation");
    }
    assert_eq!(fs::read(&h.config).unwrap(), original);
}

#[test]
fn configuration_returns_only_bounded_metadata_and_matches_the_legacy_marker() {
    let (root, h, me) = fixture();
    assert!(!me.has_config().unwrap());
    let mut input = config();
    input["apps"][0]["users"] = json!([{"userOpenId":OWNER,"userName":SECRET}]);
    h.write(&input);
    assert!(me.has_config().unwrap());
    let output = me.read_profile().unwrap();
    let marker = digest(&json!([
        "vesivo",
        APP,
        "feishu",
        "keychain",
        format!("appsecret:{APP}")
    ]));
    assert_eq!(
        output,
        json!({"appId":APP,"dpopMode":"required","proof":marker})
    );
    assert!(!output.to_string().contains(SECRET));
    assert_eq!(
        h.profile_calls.lock().unwrap().len(),
        if cfg!(windows) { 3 } else { 0 }
    );
    let request = json!({"operation":"readConfig"});
    input["apps"][0]["appSecret"] = json!(SECRET);
    h.write(&input);
    let invalid = run(&root.0, request.clone());
    if cfg!(windows) {
        assert_eq!(invalid.unwrap_err().kind, "storage");
    } else {
        assert_eq!(
            invalid.unwrap(),
            json!({"appId":APP,"dpopMode":"required","proof":null})
        );
    }
    input["apps"][0]["dpopMode"] = json!(SECRET);
    h.write(&input);
    assert_eq!(run(&root.0, request.clone()).unwrap_err().kind, "storage");
    fs::write(&h.config, vec![b' '; 262145]).unwrap();
    assert_eq!(run(&root.0, request).unwrap_err().kind, "storage");
}

#[test]
fn cleanup_requires_owner_acknowledgement_and_never_touches_other_slots() {
    let (root, h, _me) = fixture();
    h.write(&config());
    let id = Uuid::new_v4();
    let slot = feishu_directory(&root.0, Some(id));
    let create = json!({"operation":"createSlot","slot":id});
    let discard = json!({"operation":"discardSlot","slot":id});
    let reset = json!({"operation":"reset"});
    assert_eq!(run(&root.0, create.clone()).unwrap(), true);
    assert!(run(&root.0, create).is_err());
    assert_eq!(
        run(&root.0, json!({"operation":"probe","slot":id})).unwrap(),
        true
    );
    assert_eq!(fs::read_dir(slot.join("config")).unwrap().count(), 0);
    assert_eq!(
        run(&root.0, json!({"operation":"hasConfig","slot":id})).unwrap(),
        false
    );
    for (request, expected) in [(&discard, Some(id)), (&reset, None)] {
        let err = feishu_profile_operation(&root.0, request, |actual| {
            assert_eq!(actual, expected);
            Err(safe_error("permission"))
        })
        .unwrap_err();
        assert_eq!(err.kind, "permission");
        assert!(h.config.try_exists().unwrap() && slot.try_exists().unwrap());
    }
    let mut calls = Vec::new();
    let mut commit = |request: &V| {
        feishu_profile_operation(&root.0, request, |actual| {
            calls.push(actual);
            Ok(())
        })
        .unwrap()
    };
    assert_eq!(commit(&discard), true);
    assert!(h.config.try_exists().unwrap() && !slot.try_exists().unwrap());
    let base = feishu_directory(&root.0, None);
    assert_eq!(commit(&reset), true);
    assert!(!h.config.try_exists().unwrap());
    for name in [
        "home", "cwd", "tmp", "config", "cache", "data", "state", "logs",
    ] {
        crate::platform::check_private_dir(base.join(name)).unwrap();
    }
    assert_eq!(commit(&json!({"operation":"clear"})), true);
    assert!(!base.try_exists().unwrap());
    assert_eq!(calls, [Some(id), None, None]);
}

#[test]
fn calendar_only_accepts_real_iana_timezones() {
    for zone in ["UTC", "Asia/Shanghai", "America/New_York", "Etc/GMT+8"] {
        assert!(valid_timezone(zone), "{zone}");
    }
    for zone in [
        "",
        "Asia//Shanghai",
        "Asia/..",
        "../UTC",
        "UTC\0",
        "No/Such_Zone",
        "China Standard Time",
    ] {
        assert!(!valid_timezone(zone), "{zone}");
    }
}

#[cfg(windows)]
#[test]
fn windows_rejects_a_raw_device_code_from_the_service() {
    let (_root, host, mut me) = fixture();
    host.respond(
        "beginLogin",
        Ok(
            json!({"ok":true,"type":"pending","deviceCode":"raw-synthetic-value",
            "url":"https://accounts.feishu.cn/oauth/v1/authorize?user_code=mock","expiresIn":60}),
        ),
    );
    prepare(&mut me);
    me.connection_tick().unwrap();
    assert_ne!(me.connection["oauthState"], "waiting_browser");
    assert!(
        me.connection_handle("connection.openBrowser", &json!({}))
            .is_err()
    );
    assert!(me.ephemeral["deviceCode"].is_null());
    assert_eq!(host.count("beginLogin"), 1);
    assert_eq!(host.count("completeLogin"), 0);
}

#[cfg(windows)]
#[test]
fn coordinator_uses_the_service_root_and_never_the_desktop_config() {
    let (desktop, local, mut me) = fixture();
    let (_service_root, owned, _service) = fixture();
    let mut wrong = config();
    wrong["apps"][0]["appId"] = json!("cli_desktop");
    wrong["apps"][0]["appSecret"]["id"] = json!("appsecret:cli_desktop");
    local.write(&wrong);
    owned.write(&config());
    me.host = owned.clone();
    assert_eq!(me.configured_app().unwrap(), APP);
    me.reset_feishu(false).unwrap();
    assert!(!owned.config.try_exists().unwrap());
    assert_eq!(
        run(&desktop.0, json!({"operation":"readConfig"})).unwrap()["appId"],
        "cli_desktop"
    );
    assert_eq!(
        *owned.profile_calls.lock().unwrap(),
        [
            json!({"operation":"readConfig","slot":null}),
            json!({"operation":"reset","slot":null}),
        ]
    );
}
