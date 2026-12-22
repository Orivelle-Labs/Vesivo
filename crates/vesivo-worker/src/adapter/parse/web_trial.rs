//! Compare the browser trial's actual HTTP fixtures with the production
//! user command plan and parser. This module is absent from release builds.
use super::*;
#[test]
fn web_trial_readonly_requests_and_responses_match_cli_adapter() {
    let cases: Vec<V> =
        serde_json::from_str(include_str!("../../../../../test/fixtures/feishu-web.json")).unwrap();
    let mut unique = HashSet::new();
    for case in &cases {
        let name = s(&case["operation"]);
        assert!(matches!(
            name,
            "userInfo" | "listChats" | "groupMuteStatus" | "listMessages" | "messageReadStatus"
        ));
        let params = &case["params"];
        let plan = build::plan(name, params).unwrap();
        assert!(!plan.write && !plan.dry);
        assert_eq!(
            &plan.args[..7],
            [
                "api",
                s(&case["method"]),
                s(&case["path"]),
                "--as",
                "user",
                "--format",
                "json"
            ]
        );
        let query: V = plan
            .args
            .iter()
            .position(|x| x == "--params")
            .map(|i| serde_json::from_str(&plan.args[i + 1]).unwrap())
            .unwrap_or_default();
        assert_eq!(query, case["query"]);
        if plan.input.is_empty() {
            assert!(case["body"].is_null())
        } else {
            assert_eq!(
                serde_json::from_slice::<V>(&plan.input).unwrap(),
                case["body"]
            )
        }
        let http = json!({"code":0,"msg":"success","data":case["data"]});
        let direct = normalize(name, params, &http["data"]).expect("user OpenAPI response shape");
        let cli = json!({"ok":true,"identity":"user","data":case["data"]});
        let parsed = handle(
            name,
            params,
            &plan,
            Ok(Output {
                stdout: Zeroizing::new(serde_json::to_vec(&cli).unwrap()),
                stderr: Zeroizing::new(vec![]),
                exit: Some(0),
            }),
        );
        assert_eq!(direct, parsed);
        assert_eq!(direct["ok"], true);
        match name {
            "userInfo" => assert_eq!(direct["data"]["userOpenId"], "ou_me"),
            "listChats" => {
                if params["pageToken"] == "p2" {
                    assert_eq!(direct["data"]["items"][0]["chatType"], "p2p")
                }
            }
            "groupMuteStatus" => assert_eq!(direct["data"]["oc_group"], false),
            "messageReadStatus" => {
                assert_eq!(direct["data"], json!({"om_mention":true,"om_new":false}))
            }
            "listMessages" => {
                for item in vesivo_core::items(&direct["data"]["items"]) {
                    assert_eq!(item["chatId"], params["chatId"]);
                    if item["messageId"] == "om_mention" {
                        assert_eq!(item["mentionOpenIds"], json!(["ou_me"]));
                    }
                    if item["messageId"] == "om_own" {
                        assert_eq!(item["parentId"], "om_dm");
                        assert_eq!(item["sender"]["id"], "ou_me");
                    }
                    unique.insert(s(&item["messageId"]).to_owned());
                }
            }
            _ => unreachable!(),
        }
    }
    assert_eq!(unique.len(), 5);
}
