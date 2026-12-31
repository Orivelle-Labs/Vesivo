// The only non-production inputs are the CLI results and model completion.
// The request pipe, worker parser, core service, SQLite ledgers, policy
// snapshot, native consent checks and core result consumer are exercised.
use super::*;
#[cfg(windows)]
use std::io::PipeReader as FixtureReader;
#[cfg(unix)]
use std::os::unix::{io::OwnedFd, net::UnixStream as FixtureReader};
use vesivo_core::{Host, Service};

const CHAT: &str = "oc_test_chat";
const OWNER: &str = "ou_test_owner";
struct DeniedVault;
impl crate::model::Vault for DeniedVault {
    fn set(&self, _: &str, _: &[u8]) -> NativeResult<()> {
        panic!("no actual credential writes")
    }
    fn get(&self, _: &str) -> NativeResult<Vec<u8>> {
        panic!("no actual credential reads")
    }
    fn delete(&self, _: &str) -> NativeResult<()> {
        panic!("no actual credential deletion")
    }
}
struct Local(PathBuf);
impl Drop for Local {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Mock {
    #[cfg(windows)]
    profile_root: PathBuf,
    bearer: bool,
    chat: Value,
    worker: Arc<Worker>,
    now: AtomicU64,
    calls: AtomicUsize,
    decision_checks: AtomicUsize,
    fact_checks: AtomicUsize,
    reaction_at: AtomicU64,
    messages: Mutex<Vec<Value>>,
    observed: Mutex<Option<(Value, ModelRequest)>>,
}
impl Host for Mock {
    fn now(&self) -> i64 {
        self.now.load(Ordering::SeqCst) as i64
    }
    fn profile_ready(&self) -> bool {
        true
    }
    fn emit(&self, value: Value) {
        self.worker.accept_snapshot_or_reply(value, &|outward| {
            assert!(!outward.to_string().contains("img_private_fixture"));
            assert!(!outward.to_string().contains("fixture_jpeg"));
            assert!(!outward.to_string().contains("imageRequest"));
            assert!(
                vesivo_core::items(&outward["agent"]["tasks"])
                    .iter()
                    .all(|t| t["extraction"].is_null()
                        && t["delegationAnalysis"].is_null()
                        && !t["businessKey"]
                            .as_str()
                            .is_some_and(|key| key.starts_with("extract:")))
            );
            assert!(outward.pointer("/agent/learning/manualRequest").is_none());
            assert!(outward.pointer("/agent/organizationRequest").is_none());
            assert!(
                outward
                    .pointer("/agent/learning/organizationModel")
                    .is_none()
            );
            assert!(outward.pointer("/agent/learning/manualPlan").is_none());
            assert!(
                outward
                    .pointer("/agent/learning/manualSinceRevision")
                    .is_none()
            );
        })
    }
    fn call(&self, kind: &str, arg: Value) -> vesivo_core::Result<Value> {
        #[cfg(windows)]
        if kind == "profile" {
            return vesivo_core::feishu_profile_operation(&self.profile_root, &arg, |_| Ok(()));
        }
        if kind == "model" {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let event = json!({"event":"model","request":arg});
            let encoded = serde_json::to_vec(&event).unwrap();
            let decoded: Value = serde_json::from_slice(&encoded).unwrap();
            let request: ModelRequest = serde_json::from_value(decoded["request"].clone()).unwrap();
            request.validate().unwrap();
            let context = self.worker.model_context.lock().unwrap().clone();
            if request.is_organization_route() {
                return Ok(self.review_memories(context, request));
            }
            if context["agent"]["tasks"][0]["source"]["messageIds"] == json!(["om_short_answer"]) {
                assert!(self.worker.model_allowed(&request));
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Reply)
                );
                let data: Value =
                    serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
                let step = self.calls.load(Ordering::SeqCst);
                if step > 1 {
                    assert_eq!(data["answeredFact"], true);
                    assert_eq!(data["ownerQuestion"], "今天有限速吗？");
                    assert_eq!(data["ownerNote"], "没有");
                    assert!(data.get("suggestions").is_none());
                }
                if matches!(step, 3 | 4) {
                    assert_eq!(request.tools.len(), 1);
                    assert_eq!(request.tools[0].name, "messages_reply");
                } else {
                    assert!(request.tools.is_empty());
                }
                let content = match step {
                    1 if request.is_owner_decision() => {
                        r#"{"fact":"今天有限速吗？","suggestions":["有","没有"]}"#
                    }
                    2 if request.is_owner_decision() => {
                        r#"{"basis":"answered","facts":[{"source":"ownerNote","quote":"没有"}]}"#
                    }
                    3 => r#"{"fact":"今天有没有限速？"}"#,
                    4 if data["proposedFactQuestion"] == "今天有没有限速？" => {
                        "今天没有限速。"
                    }
                    5 if request.is_owner_fact_review()
                        && data["candidate"] == "今天没有限速。" =>
                    {
                        assert!(data.get("proposedFactQuestion").is_none());
                        r#"{"facts":[{"claim":"今天没有限速","evidence":{"source":"ownerNote","quote":"没有"}}]}"#
                    }
                    _ => panic!("unexpected step {step}"),
                };
                return Ok(json!({"ok":true,"callId":request.call_id,
                    "modelFingerprint":request.model_fingerprint,
                    "message":{"role":"assistant","content":content},
                    "usage":{"promptTokens":15,"completionTokens":6,"totalTokens":21}}));
            }
            // Other reply fixtures represent turns that need no owner choice.
            // Exercise the separately authorized no-tool check before drafting.
            if request.is_owner_decision() || request.is_owner_fact_review() {
                assert!(self.worker.model_allowed(&request));
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Reply)
                );
                assert!(request.tools.is_empty());
                let mut altered = request.clone();
                altered.messages[1].content = Some("different conversation".into());
                assert!(!self.worker.model_allowed(&altered));
                let content = if request.is_owner_fact_review() {
                    self.fact_checks.fetch_add(1, Ordering::SeqCst);
                    assert!(request.images.is_empty());
                    let data: Value =
                        serde_json::from_str(request.messages[1].content.as_deref().unwrap())
                            .unwrap();
                    assert!(data["candidate"].is_string());
                    assert!(
                        data.get("preferences").is_none() && data.get("previousDraft").is_none()
                    );
                    r#"{"facts":[]}"#
                } else {
                    self.decision_checks.fetch_add(1, Ordering::SeqCst);
                    r#"{"basis":"independent","facts":[]}"#
                };
                return Ok(json!({"ok":true,"callId":request.call_id,
                    "modelFingerprint":request.model_fingerprint,
                    "message":{"role":"assistant","content":content},
                    "usage":{"promptTokens":15,"completionTokens":6,"totalTokens":21}}));
            }
            let task = &context["agent"]["tasks"][0];
            if task["learning"].is_object() && !request.images.is_empty() {
                return Ok(self.learn_with_image(context, request));
            }
            let suggest = task["source"]["messageIds"] == json!(["om_reaction_target"]);
            if suggest || task["source"]["messageIds"] == json!(["om_reaction_answer"]) {
                assert!(self.worker.model_allowed(&request));
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Reply)
                );
                assert!(request.images.is_empty());
                assert_eq!(request.tools.len(), 1);
                assert_eq!(request.tools[0].name, "messages_reply");
                assert!(!context.to_string().contains("ownerReactions"));
                let control = if suggest {
                    r#"{"reaction":"OK"}"#
                } else {
                    r#"{"skip":true,"reactionResolved":true}"#
                };
                let result = json!({"status":"completed","output":[{"type":"message","role":"assistant",
                    "content":[{"type":"output_text","text":control}]}],
                    "usage":{"input_tokens":31,"output_tokens":11,"total_tokens":42}});
                let mut reply = Value::Null;
                for plan in [false, true] {
                    let body = crate::responses::wire(&request, "fixture", plan);
                    assert_eq!(body["tool_choice"], "auto");
                    let input: Value =
                        serde_json::from_str(body["input"][1]["content"].as_str().unwrap())
                            .unwrap();
                    assert_eq!(input["messages"][0]["speaker"], "me");
                    assert_eq!(input["messages"][0]["text"], "[图片] 按上次的方案放行吗？");
                    assert_eq!(input["messages"][1]["text"], "可以呀");
                    if suggest {
                        assert_eq!(input["messages"][1]["previousReactions"], json!(["OK"]));
                        assert_eq!(input["messages"][2]["messageId"], "om_reaction_target");
                        assert_eq!(
                            input["reactionHistory"],
                            json!([{"emojiType":"OK","uses":1}])
                        );
                        assert!(!body.to_string().contains("messages_react"));
                    } else {
                        assert_eq!(input["messages"][1]["myReactions"], json!(["OK"]));
                        assert!(input.get("reactionHistory").is_none());
                    }
                    for private in [OWNER, "img_caption_private", "actionTimeMs"] {
                        assert!(!body.to_string().contains(private));
                    }
                    let normalized = crate::responses::normalize(&request, &result, plan).unwrap();
                    if plan {
                        assert_eq!(normalized, reply)
                    } else {
                        reply = normalized;
                    }
                }
                return Ok(reply);
            }
            if task["focusAnalysis"].is_string() || task["focusDraft"].is_object() {
                use crate::protocol::ModelPurpose;
                let rule = &context["agent"]["focus"]["rules"][0];
                assert!(rule.get("confirm").is_none());
                assert!(self.worker.claim_summary_if_manual(&request));
                assert!(self.worker.model_allowed(&request));
                let purpose = self.worker.model_purpose(&request);
                assert_eq!(request.tools.len(), 1);
                let content = if task["focusAnalysis"].is_string() {
                    assert_eq!(task["focusAnalysis"], rule["ruleId"]);
                    assert_eq!(purpose, Some(ModelPurpose::Task));
                    assert_eq!(request.tools[0].name, "memory_search");
                    let input: Value =
                        serde_json::from_str(request.messages[1].content.as_deref().unwrap())
                            .unwrap();
                    assert_eq!(input["incoming"][0]["id"], "om_focus");
                    if self.calls.load(Ordering::SeqCst) == 1 {
                        return Ok(json!({"ok":false,"callId":request.call_id,
                            "modelFingerprint":request.model_fingerprint,
                            "error":{"kind":"network","message":"模型服务返回 HTTP 503，本轮请求未完成。"}}));
                    }
                    json!({"items":[{"topic":"发布进展","key":"","title":"发布延期",
                        "level":"important","status":"open","summary":"发布延至明天",
                        "reason":"关注延期","suggestion":"核对发布时间","sources":["om_focus"]}]})
                    .to_string()
                } else {
                    assert_eq!(task["focusDraft"]["ruleId"], rule["ruleId"]);
                    assert_eq!(purpose, Some(ModelPurpose::Reply));
                    assert_eq!(request.tools[0].name, "messages_reply");
                    "我来核对发布时间。".to_owned()
                };
                return Ok(json!({"ok":true,"callId":request.call_id,
                    "modelFingerprint":request.model_fingerprint,
                    "message":{"role":"assistant","content":content},
                    "usage":{"promptTokens":19,"completionTokens":5,"totalTokens":24}}));
            }
            if request.is_delegation_analysis() {
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Task)
                );
                assert!(request.tools.is_empty() && request.images.is_empty());
                assert!(self.worker.model_allowed(&request));
                let mut other = request.clone();
                other.messages[1].content = Some("changed".into());
                assert!(!self.worker.model_allowed(&other));
                let mut different = request.clone();
                different.messages[0].content = Some(vesivo_core::TASK_EXTRACTION_PROMPT.into());
                assert!(!self.worker.model_allowed(&different));
                let mut revoked = context.clone();
                revoked["readGrants"][0]["decision"] = json!("revoked");
                *self.worker.model_context.lock().unwrap() = revoked;
                assert!(!self.worker.model_allowed(&request));
                *self.worker.model_context.lock().unwrap() = context;
                let body: Value =
                    serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
                let mut plan = json!({"stage":"first","kind":"ask","title":"确认进展","target":1,
                    "candidates":[{"index":1,"reason":"本人已指定该会话。"}],
                    "plan":"询问当前进展。","completionCriteria":"取得明确答复。","draft":"目前进展如何？"});
                if body["tasks"].is_array() && body["messages"].is_array() {
                    assert_eq!(body["tasks"][0]["title"], "支付改造提测");
                    assert_eq!(body["messages"][0]["text"], "支付改造提测后发现阻塞。");
                    assert_eq!(body["messages"][0]["candidates"], json!([1]));
                    assert!(!body.to_string().contains("om_payment_after"));
                    plan = json!({"matches":[{"task":1,"message":1,"state":"blocked","proof":"支付改造提测后发现阻塞"}]});
                } else if body["instruction"] == "先观察支付改造提测进度" {
                    plan = json!({"stage":"observe","kind":"track","title":"支付改造提测","target":1,
                        "candidates":[{"index":1,"reason":"本人已指定该会话。"}],
                        "plan":"先观察进展。","completionCriteria":"确认已提测。"});
                } else if body["goal"] == "先观察支付改造提测进度" {
                    assert_eq!(body["contacts"][0]["confirmed"], true);
                    assert_eq!(body["contacts"][0]["sent"], false);
                    assert_eq!(body["new"][0]["text"], "支付改造提测可能延期。");
                    plan = json!({"action":"follow","summary":"提测可能延期。","target":1,
                        "draft":"目前卡在哪里，什么时候可以提测？","evidence":[1]});
                }
                return Ok(
                    json!({"ok":true,"callId":request.call_id,"modelFingerprint":request.model_fingerprint,
                    "message":{"role":"assistant","content":plan.to_string()},
                    "usage":{"promptTokens":19,"completionTokens":5,"totalTokens":24}}),
                );
            }
            if request.is_task_extraction() {
                assert!(
                    request.messages[0]
                        .content
                        .as_deref()
                        .unwrap()
                        .contains("{object}")
                );
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Task)
                );
                assert!(self.worker.claim_summary_if_manual(&request));
                assert!(self.worker.model_allowed(&request));
                let mut other = request.clone();
                other.messages[1].content = Some("different".into());
                assert!(!self.worker.model_allowed(&other));
                let group = self.chat["chatType"] == "group";
                let second = self.calls.load(Ordering::SeqCst) == 2;
                let text = if group && second {
                    json!({"progress":1})
                } else if group {
                    json!({"tasks":[{"kind":"waiting","owner":2,"context":[1],"title":"等{object}修好后复测","object":"导出功能","date":null,"existing":null}]})
                } else if second {
                    json!({"tasks":[],"completed":[{"owner":3,"existing":1}]})
                } else {
                    json!({"tasks":[{
                        "owner":2,"context":[1],"title":"带上{object}","object":"收据","date":"明天","existing":null
                    }]})
                }.to_string();
                let result = json!({"status":"completed","output":[{
                    "type":"message","role":"assistant","content":[{"type":"output_text","text":text}]
                }],"usage":{"input_tokens":25,"output_tokens":32,"total_tokens":57}});
                let mut reply = Value::Null;
                for plan in [false, true] {
                    let wire = crate::responses::wire(&request, "fixture", plan);
                    assert!(wire.get("tools").is_none() && wire.get("tool_choice").is_none());
                    let input: Value =
                        serde_json::from_str(wire["input"][1]["content"].as_str().unwrap())
                            .unwrap();
                    assert!(!input.to_string().contains(OWNER));
                    if group {
                        assert!(!input.to_string().contains(CHAT));
                        assert!(!input.to_string().contains("om_"));
                        if second {
                            assert_eq!(input["progressOnly"], true);
                            assert_eq!(input["kind"], "waiting");
                            assert_eq!(input["updates"][0]["text"], "已经修复，可以验证了。");
                            assert!(input.get("messages").is_none());
                        } else {
                            assert_eq!(input["groupParticipation"], true);
                            assert_eq!(input["messages"][1]["candidate"], true);
                            assert_eq!(input["messages"][1]["text"], "等修好了我再复测。");
                        }
                    } else {
                        assert_eq!(input["messages"][0]["text"], "明天能带上收据吗？");
                        assert_eq!(input["messages"][1]["text"], "好，我给你带过去");
                    }
                    if !group && second {
                        assert_eq!(input["open"], json!([{"id":1,"title":"带上收据"}]));
                        assert_eq!(input["messages"][2]["replyTo"], 1);
                        assert_eq!(input["messages"][2]["canComplete"], 1);
                        assert_eq!(input["messages"][2]["text"], "已经交给你了。");
                        assert!(!input.to_string().contains("om_"));
                    }
                    let normalized = crate::responses::normalize(&request, &result, plan).unwrap();
                    if plan {
                        assert_eq!(normalized, reply)
                    } else {
                        reply = normalized
                    }
                }
                return Ok(reply);
            }
            if context["agent"]["tasks"][0]["imageSources"] == json!(["om_stack", "om_stack"]) {
                assert!(self.worker.model_allowed(&request));
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Reply)
                );
                // Count just the rejected draft, observations and final synthesis.
                let index =
                    self.calls.load(Ordering::SeqCst) - self.decision_checks.load(Ordering::SeqCst);
                if index == 1 {
                    assert_eq!(request.images.len(), 2);
                    assert_eq!(request.tools[0].name, "messages_reply");
                    return Ok(
                        json!({"ok":false,"callId":request.call_id,"modelFingerprint":request.model_fingerprint,
                        "error":{"kind":"unsupported","message":"模型服务返回 HTTP 413，本轮请求未完成。"}}),
                    );
                }
                let mut altered = request.clone();
                altered.messages[1].content = Some("different conversation".into());
                assert!(!self.worker.model_allowed(&altered));
                let mut earlier = request.clone();
                earlier.call_id = "different".into();
                assert!(!self.worker.model_allowed(&earlier));
                let input: Value =
                    serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
                let answer = if index == 4 {
                    assert!(request.images.is_empty());
                    assert_eq!(request.tools[0].name, "messages_reply");
                    assert_eq!(input["imageAnalysis"][0]["findings"], "第一张为 12。");
                    assert_eq!(input["imageAnalysis"][1]["findings"], "第二张为 15。");
                    "总量增加 3。"
                } else {
                    assert!(request.is_image_observation());
                    assert_eq!(request.images.len(), 1);
                    assert_eq!(input["imageStart"], index - 1);
                    let mut missing = request.clone();
                    missing.images.clear();
                    assert!(!self.worker.model_allowed(&missing));
                    for plan in [false, true] {
                        let body = crate::responses::wire(&request, "fixture", plan);
                        assert!(body.get("tools").is_none());
                        assert_eq!(
                            body["input"][1]["content"][1]["text"],
                            format!("图片 {} · 消息 om_stack", index - 1)
                        );
                    }
                    if index == 2 {
                        "第一张为 12。"
                    } else {
                        "第二张为 15。"
                    }
                };
                return Ok(
                    json!({"ok":true,"callId":request.call_id,"modelFingerprint":request.model_fingerprint,
                    "message":{"role":"assistant","content":answer},"usage":{"promptTokens":15,"completionTokens":6,"totalTokens":21}}),
                );
            }
            if !request.images.is_empty() {
                assert_eq!(
                    self.worker.model_purpose(&request),
                    Some(crate::protocol::ModelPurpose::Reply)
                );
                assert!(self.worker.model_allowed(&request));
                assert!(self.worker.claim_summary_if_manual(&request));
                assert_eq!(request.images.len(), 1);
                assert_eq!(request.images[0].message_id, "om_photo");
                assert!(!context.to_string().contains(&request.images[0].jpeg));
                let body = crate::responses::wire(&request, "fixture", false);
                let parts = &body["input"][1]["content"];
                assert_eq!(parts[2]["type"], "input_image");
                assert_eq!(
                    parts[2]["image_url"],
                    format!("data:image/jpeg;base64,{}", request.images[0].jpeg)
                );
                assert!(!body.to_string().contains("img_private_fixture"));
                let d: Value = serde_json::from_str(parts[0]["text"].as_str().unwrap()).unwrap();
                assert_eq!(d["messages"][0]["text"], "看一下这张图");
                assert_eq!(d["messages"][1]["text"], "[图片]");
                assert_eq!(d["messages"][2]["text"], "几点开始？");
                let mut missing = request.clone();
                missing.images.clear();
                assert!(!self.worker.model_allowed(&missing));
                *self.observed.lock().unwrap() = Some((context, request));
                return Ok(
                    json!({"callId":arg["callId"],"modelFingerprint":arg["modelFingerprint"],"ok":true,
                    "message":{"role":"assistant","content":"图上标注的是下午三点。"},
                    "usage":{"promptTokens":19,"completionTokens":5,"totalTokens":24}}),
                );
            }
            assert_eq!(
                self.worker.model_purpose(&request),
                Some(crate::protocol::ModelPurpose::Learning)
            );
            assert!(!self.worker.model_allowed(&request));
            let mut tampered = request.clone();
            tampered.tools[0].name = "messages_reply".into();
            assert!(!self.worker.claim_summary_if_manual(&tampered));
            let mut data: Value =
                serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
            let selected = data.get("messages").is_some();
            if selected {
                self.check_summary_selection(&request, &data);
            } else if data.is_object() {
                assert_eq!(
                    data["existing"],
                    json!([{"category":"preference","text":"回复简洁"}])
                );
                for forged in [
                    json!(["回复简洁"]),
                    json!([{"category":"knowledge","text":"回复简洁"}]),
                    json!([{"category":"preference","text":"非当前会话内容"}]),
                ] {
                    data["existing"] = forged;
                    tampered = request.clone();
                    tampered.messages[1].content = Some(data.to_string());
                    assert!(!self.worker.claim_summary_if_manual(&tampered));
                }
            }
            assert!(self.worker.claim_summary_if_manual(&request));
            assert!(self.worker.model_allowed(&request));
            assert!(!self.worker.claim_summary_if_manual(&request));
            assert!(!self.worker.model_allowed(&tampered));
            tampered = request.clone();
            tampered.messages[1].content = Some("[{}]".into());
            assert!(!self.worker.model_allowed(&tampered));
            let before = self.worker.model.inference_generation();
            self.worker.update_credential_context(&context);
            assert_eq!(self.worker.model.inference_generation(), before);
            assert!(self.worker.model_allowed(&request));
            self.worker.finish_manual_call(&request.call_id, true);
            assert!(!self.worker.model_allowed(&request));
            assert!(!self.worker.claim_summary_if_manual(&request));
            *self.observed.lock().unwrap() = Some((context, request));
            let mut notes = vec![];
            if selected {
                notes.push(json!({"category":"knowledge","case":{"problem":"测试数据","conditions":"测试时",
                    "action":"按发言要求仅用合成数据","result":"未说明"},"indices":[0]}));
                if data["messages"].as_array().unwrap().len() == 2 {
                    notes.push(
                        json!({"category":"preference","text":"回复时先说结论。","indices":[1]}),
                    );
                }
            }
            let content = json!({"notes":notes}).to_string();
            return Ok(
                json!({"callId":arg["callId"],"modelFingerprint":arg["modelFingerprint"],"ok":true,
                "message":{"role":"assistant","content":content},"usage":{"promptTokens":19,"completionTokens":5,"totalTokens":24}}),
            );
        }
        assert_eq!(kind, "cli");
        const SCOPES: &[&str] = &[
            "im:chat:read",
            "im:message",
            "im:message.p2p_msg:get_as_user",
            "im:message.group_msg:get_as_user",
            "im:message.reactions:read",
        ];
        let data = match arg["name"].as_str().unwrap() {
            "beginLogin" if self.bearer => {
                return Ok(json!({"ok":true,"type":"pending",
                "deviceCode":self.id(),"url":"https://accounts.feishu.cn/oauth/v1/authorize?user_code=fixture","expiresIn":60}));
            }
            "completeLogin" if self.bearer => {
                return Ok(json!({"ok":true,"type":"complete","userOpenId":OWNER,
                "granted":SCOPES,"missing":[],"refreshIssued":true,"expiresAt":"2031-01-01T09:00:00Z"}));
            }
            "authStatus" => {
                assert_eq!(arg["params"]["preferred"] == true, self.bearer);
                let mut status = json!({"userOpenId":OWNER,"appId":"cli_fixture","status":"ready","brand":"feishu","scopes":SCOPES});
                if self.bearer {
                    status["tokenType"] = json!("Bearer");
                    status["refreshTokenPresent"] = json!(true);
                    status["expiresAt"] = json!("2031-01-01T09:00:00Z");
                } else {
                    status["tokenType"] = json!("DPoP");
                    status["dpopKeyStatus"] = json!("available");
                    status["dpopKeyProvider"] = json!("software-file");
                    status["dpopKeySecurityLevel"] = json!("L3");
                }
                status
            }
            "userInfo" => json!({"userOpenId":OWNER,"tenantId":"tenant_fixture"}),
            "listChats" => json!({"items":[self.chat],"hasMore":false,"nextPageToken":null}),
            "listMessages" => {
                json!({"items":self.messages.lock().unwrap().clone(),"hasMore":false,"nextPageToken":null})
            }
            "messageImage" => {
                use base64::Engine;
                if arg["params"]["messageId"] == "om_stack" {
                    assert!(matches!(
                        arg["params"]["imageKey"].as_str(),
                        Some("img_first" | "img_second")
                    ));
                } else {
                    assert_eq!(
                        arg["params"],
                        json!({"messageId":"om_photo","imageKey":"img_private_fixture"})
                    );
                }
                let bytes = b"\xff\xd8\xff\xe0fixture_jpeg_synthetic_payload_only\xff\xd9";
                json!({"messageId":arg["params"]["messageId"],"jpeg":base64::engine::general_purpose::STANDARD.encode(bytes)})
            }
            "groupMuteStatus" => json!({}),
            "messageReadStatus" => json!({}),
            "getMessage" if arg["params"]["messageId"] == "om_reaction_target" => {
                json!({"message":self.messages.lock().unwrap().last().unwrap()})
            }
            "addMessageReaction" => {
                assert_eq!(
                    arg["params"],
                    json!({"messageId":"om_reaction_target","emojiType":"OK",
                    "userOpenId":OWNER,"dryRun":false})
                );
                let now = self.now() as u64;
                assert_eq!(self.reaction_at.swap(now, Ordering::SeqCst), 0);
                json!({"messageId":"om_reaction_target","emojiType":"OK","actionTimeMs":now})
            }
            "messageReactions" => {
                assert_eq!(arg["params"]["userOpenId"], OWNER);
                let mut reactions = json!({});
                let at = self.reaction_at.load(Ordering::SeqCst);
                for id in arg["params"]["messageIds"].as_array().unwrap() {
                    reactions[id.as_str().unwrap()] = if id == "om_reaction_answer" {
                        json!([{"emojiType":"OK","actionTimeMs":self.now()-50}])
                    } else if id == "om_reaction_target" && at != 0 {
                        json!([{"emojiType":"OK","actionTimeMs":at}])
                    } else {
                        json!([])
                    };
                }
                reactions
            }
            _ => panic!("unexpected operation {}", arg["name"]),
        };
        Ok(json!({"ok":true,"kind":"success","identity":"user","data":data}))
    }
}

impl Mock {
    fn learn_with_image(&self, state: Value, request: ModelRequest) -> Value {
        let worker = &self.worker;
        assert_eq!(
            worker.model_purpose(&request),
            Some(crate::protocol::ModelPurpose::Learning)
        );
        assert_eq!(request.images.len(), 1);
        assert_eq!(request.images[0].message_id, "om_photo");
        assert!(!state.to_string().contains(&request.images[0].jpeg));
        let task = &state["agent"]["tasks"][0];
        let manual = manual_task(task);
        assert_eq!(worker.model_allowed(&request), !manual);
        let permitted = |request: &ModelRequest| {
            worker.claim_summary_if_manual(request) && worker.model_allowed(request)
        };
        let mut missing = request.clone();
        missing.images.clear();
        assert!(!permitted(&missing));
        let mut unrelated = request.clone();
        unrelated.images[0].message_id = "om_other".into();
        assert!(!permitted(&unrelated));
        let mut altered = request.clone();
        altered.images[0].jpeg.replace_range(10..11, "A");
        assert_ne!(altered.images[0].jpeg, request.images[0].jpeg);
        altered.validate().unwrap();
        assert!(!permitted(&altered));
        let mut input = request.clone();
        input.messages[1].content = Some("[{\"imageCount\":1,\"actual\":\"other\"}]".into());
        assert!(!permitted(&input));
        assert!(permitted(&request));
        if manual {
            assert!(!worker.claim_summary_if_manual(&request));
        } else {
            assert!(worker.manual_summary.lock().unwrap().is_none());
            assert_eq!(state["agent"]["learning"]["scheduled"], true);
        }
        for key in ["imageHash", "callId", "inputHash", "taskId"] {
            let mut changed = task.clone();
            changed["imageRequest"][key] = json!("other");
            assert!(!learning_images_match(&state, &changed, &request), "{key}");
        }
        let mut paused = state.clone();
        paused["readGrants"][0]["collectionPaused"] = json!(true);
        assert!(!learning_images_match(&paused, task, &request));
        let selected = task["learning"]["selection"].is_object();
        if !selected {
            let mut no_opt_in = state.clone();
            no_opt_in["agent"]["learning"]["includeImages"] = json!(false);
            assert!(!learning_images_match(&no_opt_in, task, &request));
            for stale in [Value::Null, json!(0), json!(u64::MAX)] {
                let mut invalid = state.clone();
                invalid["agent"]["learning"]["imagesSince"] = stale;
                assert!(!learning_images_match(&invalid, task, &request));
            }
        }
        for plan in [false, true] {
            let body = crate::responses::wire(&request, "fixture", plan);
            let content = &body["input"][1]["content"];
            let data: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            if selected {
                assert_eq!(data["messages"][0]["imageCount"], 1);
            } else {
                assert_eq!(data[0]["imageIndices"], json!([1]));
            }
            assert_eq!(content[1]["text"], "图片 1");
            assert_eq!(content[2]["type"], "input_image");
            assert_eq!(
                content[2]["image_url"],
                format!("data:image/jpeg;base64,{}", request.images[0].jpeg)
            );
            for private in [
                "om_photo",
                "img_private_fixture",
                "om_reply",
                "ou_peer",
                OWNER,
            ] {
                assert!(!body.to_string().contains(private), "{private}");
            }
        }
        if manual {
            worker.finish_manual_call(&request.call_id, true);
            assert!(!worker.model_allowed(&request));
        }
        let result = json!({"callId":request.call_id,"modelFingerprint":request.model_fingerprint,
            "ok":true,"message":{"role":"assistant","content":"{\"notes\":[]}"},
            "usage":{"promptTokens":31,"completionTokens":7,"totalTokens":38}});
        *self.observed.lock().unwrap() = Some((state, request));
        result
    }

    fn check_summary_selection(&self, request: &ModelRequest, data: &Value) {
        assert_eq!(
            request.messages[0].content.as_deref(),
            Some(vesivo_core::SUMMARY_PROMPT)
        );
        let rows = data["messages"].as_array().unwrap();
        assert_eq!(data.as_object().unwrap().len(), 1);
        assert!(!data.to_string().contains(OWNER));
        if rows.len() == 1 {
            assert_eq!(rows[0]["text"], "仅用于合成学习测试");
            assert_eq!(rows[0]["speaker"], "本人");
        }
        let reject = |body: String| {
            let mut forged = request.clone();
            forged.messages[1].content = Some(body);
            assert!(!self.worker.claim_summary_if_manual(&forged));
        };
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["index"], i);
            assert_eq!(row.as_object().unwrap().len(), 4);
            for (field, value) in [
                ("index", json!(i + 1)),
                ("text", json!("未勾选的另一条消息")),
                ("time", json!(0)),
                (
                    "speaker",
                    json!(if row["speaker"] == "本人" {
                        "对方"
                    } else {
                        "本人"
                    }),
                ),
                ("category", json!("preference")),
            ] {
                let mut changed = data.clone();
                changed["messages"][i][field] = value;
                reject(changed.to_string());
            }
        }
        for key in ["messages", "category", "existing", "context"] {
            let mut changed = data.clone();
            changed[key] = json!(["未勾选的另一条消息"]);
            reject(changed.to_string());
        }
        let mut more = data.clone();
        more["messages"]
            .as_array_mut()
            .unwrap()
            .push(rows[0].clone());
        reject(more.to_string());
        let duplicate =
            data.to_string()
                .replacen(r#""text":"#, r#""text":"未勾选的另一条消息","text":"#, 1);
        assert_eq!(serde_json::from_str::<Value>(&duplicate).unwrap(), *data);
        reject(duplicate);
    }

    fn review_memories(&self, state: Value, request: ModelRequest) -> Value {
        let worker = &self.worker;
        assert!(request.is_memory_organization());
        assert!(request.tools.is_empty() && request.images.is_empty());
        assert!(state["agent"]["organizationRequest"]["callId"] == request.call_id);
        assert_eq!(worker.model_purpose(&request), None);
        let mut altered = request.clone();
        altered.messages[1].content = Some("另一批正文".to_string());
        assert!(!worker.claim_model_request(&altered));
        assert!(worker.claim_model_request(&request));
        assert!(!worker.claim_model_request(&request));
        assert!(!worker.model_allowed(&altered));
        assert!(worker.model_allowed(&request));
        assert_eq!(
            worker.model_purpose(&request),
            Some(crate::protocol::ModelPurpose::Learning)
        );
        let generation = worker.model.inference_generation();
        worker.update_credential_context(&state);
        assert_eq!(worker.model.inference_generation(), generation);
        assert!(worker.model_allowed(&request));
        worker.organization().finish(&request.call_id, true);
        assert!(!worker.model_allowed(&request));
        assert!(!worker.claim_model_request(&request));
        let result = json!({"groups":[{"indices":[0,1],"kind":"duplicate","title":"回复顺序",
            "suggestedText":"先给出结论，再解释原因。"}]});
        let response = json!({"callId":request.call_id,"modelFingerprint":request.model_fingerprint,"ok":true,
            "message":{"role":"assistant","content":result.to_string()},
            "usage":{"promptTokens":35,"completionTokens":12,"totalTokens":47}});
        *self.observed.lock().unwrap() = Some((state, request));
        response
    }
}

struct Harness {
    core: Service,
    host: Arc<Mock>,
    pipe: BufReader<FixtureReader>,
    _root: Local,
}
impl Harness {
    fn new() -> Self {
        Self::with_bearer(false)
    }
    fn with_bearer(bearer: bool) -> Self {
        Self::with_chat(
            bearer,
            json!({"chatId":CHAT,"chatType":"p2p","chatMode":"p2p","name":"本地测试",
                "p2pTargetType":"user","p2pTargetId":"ou_peer"}),
        )
    }
    fn with_chat(bearer: bool, chat: Value) -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.local/native-summary")
            .join(uuid::Uuid::new_v4().to_string());
        vesivo_core::platform::create_private_dir_all(path.join("external/v1/feishu/config"))
            .unwrap();
        let root = Local(path.canonicalize().unwrap());
        let file = root.0.join("external/v1/feishu/config/config.json");
        fs::write(
            &file,
            json!({"apps":[{"name":"vesivo","appId":"cli_fixture","brand":"feishu","users":[],"appSecret":{"source":"keychain","id":"appsecret:cli_fixture"},"dpopMode":if bearer {"preferred"} else {"required"}}]})
                .to_string(),
        )
        .unwrap();
        vesivo_core::platform::set_private_file(file).unwrap();
        let model = Arc::new(
            ModelStore::open_with_vault(&root.0.join("native.sqlite"), Arc::new(DeniedVault))
                .unwrap(),
        );
        #[cfg(unix)]
        let (sender, rx) = {
            let (sender, rx) = FixtureReader::pair().unwrap();
            rx.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            (ChildStdin::from(OwnedFd::from(sender)), rx)
        };
        #[cfg(windows)]
        let (sender, rx) = {
            let (rx, tx) = std::io::pipe().unwrap();
            (
                fs::File::from(std::os::windows::io::OwnedHandle::from(tx)),
                rx,
            )
        };
        let worker = Arc::new(Worker {
            child: Mutex::new(None),
            stdin: Mutex::new(Some(sender)),
            pending: Default::default(),
            revision: 0.into(),
            stopped: false.into(),
            credential_context: Default::default(),
            auth_navigation: Default::default(),
            model_context: Default::default(),
            manual_summary: Default::default(),
            organization: Default::default(),
            model_metadata: Default::default(),
            model_jobs: 0.into(),
            model,
        });
        let host = Arc::new(Mock {
            #[cfg(windows)]
            profile_root: root.0.clone(),
            bearer,
            chat,
            worker,
            now: (now_ms() / 1000 * 1000).into(),
            calls: 0.into(),
            decision_checks: 0.into(),
            fact_checks: 0.into(),
            reaction_at: 0.into(),
            messages: Default::default(),
            observed: Default::default(),
        });
        let core = Service::open(&root.0, host.clone()).unwrap();
        Self {
            core,
            host,
            pipe: BufReader::new(rx),
            _root: root,
        }
    }
    fn req(&self, m: &str, p: Value) -> ProductRequest {
        ProductRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            method: m.into(),
            params: p,
            expected_revision: self.core.snapshot().unwrap()["revision"].as_u64(),
        }
    }
    fn send(&mut self, m: &str, p: Value) -> Value {
        let r = self.req(m, p);
        self.send_request(r)
    }
    fn send_request(&mut self, r: ProductRequest) -> Value {
        let m = r.method.clone();
        let internal = vesivo_core::internal_method(&m);
        if !internal {
            crate::protocol::validate_request(&r).unwrap();
        }
        let worker = self.host.worker.clone();
        let joining = thread::spawn(move || worker.call(r));
        let mut line = String::new();
        self.pipe.read_line(&mut line).unwrap();
        let req = serde_json::from_str::<Value>(&line).unwrap();
        let reply = self.core.handle(&req, internal);
        self.host.worker.accept_snapshot_or_reply(reply, &|_| {});
        let reply = joining.join().unwrap().unwrap();
        assert_eq!(reply["ok"], true, "{m}: {}", reply["error"]);
        assert!(reply.pointer("/data/agent/organizationRequest").is_none());
        assert!(
            reply
                .pointer("/data/agent/learning/organizationModel")
                .is_none()
        );
        assert!(
            reply
                .pointer("/data/agent/learning/manualSinceRevision")
                .is_none()
        );
        reply["data"].clone()
    }
    fn prepare_inbox(&mut self, active: bool) -> Value {
        let fp = "f".repeat(64);
        self.send("runtime.startup", json!({}));
        self.send(
            "connection.prepare",
            json!({"acceptIndependentStorage":true}),
        );
        let c = if self.host.bearer {
            self.send("connection.start", json!({"mode":"create"}));
            self.core.tick().unwrap();
            self.send("connection.complete", json!({}));
            self.core.tick().unwrap();
            let state = self.core.snapshot().unwrap();
            assert_eq!(state["connection"]["refresh"]["tokenType"], "Bearer");
            state
        } else {
            self.send("connection.start", json!({"mode":"restore"}))
        };
        assert_eq!(c["connection"]["identityState"], "awaiting_confirmation");
        self.send("connection.confirmIdentity", json!({}));
        self.send(
            "native.modelChanged",
            json!({"model":{"fingerprint":fp,"ready":true,"protocol":"openai-responses"}}),
        );
        self.send("runtime.pause", json!({"paused":false}));
        self.send("chats.discover", json!({"chatType":"all","recent":true}));
        let s = self.send(
            "reading.inbox",
            json!({"confirm":true,"drafts":active,"modelFingerprint":active.then_some(&fp)}),
        );
        self.core.tick().unwrap();
        s["readGrants"][0]["grantId"].clone()
    }
    fn prepare(&mut self, active: bool) -> Value {
        let fp = "f".repeat(64);
        let grant = self.prepare_inbox(active);
        self.send(
            "agent.learning",
            json!({"enabled":true,"scheduled":false,"hour":22,"weekDay":0,"modelFingerprint":fp}),
        );
        if !active {
            self.send("agent.configure", json!({"enabled":false}));
        }
        self.host.now.fetch_add(31000, Ordering::SeqCst);
        self.host.messages.lock().unwrap().push(
            json!({"messageId":"om_test","chatId":CHAT,"msgType":"text","text":"仅用于合成学习测试",
            "sender":{"type":"user","id":OWNER},"createTimeMs":self.host.now()-100}),
        );
        self.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
        self.core.tick().unwrap();
        let view = self.core.snapshot().unwrap();
        assert_eq!(view["agent"]["enabled"], active);
        let learning = &view["agent"]["learning"];
        assert_eq!(learning["manualCount"], 1, "{learning}");
        let mut params = json!({"modelFingerprint":fp});
        if !active {
            assert!(view["agent"]["policies"].as_array().unwrap().is_empty());
            assert!(learning["confirmation"].is_string());
            assert!(
                self.host
                    .worker
                    .request_manual_summary(&self.req("agent.learnNow", params.clone()))
                    .is_err()
            );
            params["confirmation"] = learning["confirmation"].clone();
        }
        params
    }
}
#[tokio::test]
async fn memory_organization_uses_the_learning_route_with_no_agent_or_daily_summary_prerequisite() {
    use crate::protocol::ModelPurpose;

    for weekly in [false, true] {
        let mut h = Harness::new();
        let now = h.host.now.load(Ordering::SeqCst);
        if weekly {
            h.host.now.store(now - 8 * 86400000, Ordering::SeqCst);
        }
        h.prepare_inbox(weekly);
        h.send("agent.configure", json!({"enabled":weekly}));
        let fp = "f".repeat(64);
        if weekly {
            h.send(
                "agent.learning",
                json!({"enabled":true,"scheduled":false,"weekly":true,
                "weekDay":0,"hour":22,"weeklyHour":5,"modelFingerprint":fp}),
            );
            h.host.now.store(now, Ordering::SeqCst);
        }
        for text in ["先说结论。", "把判断放在回复开头。"] {
            h.send(
                "memory.save",
                json!({"chatId":CHAT,"category":"preference","text":text,
                "expiresAtMs":null,"allowedChatIds":[CHAT]}),
            );
        }
        let before = h.core.snapshot().unwrap();
        assert_eq!(before["agent"]["enabled"], weekly);
        assert_eq!(before["agent"]["learning"]["enabled"], weekly);
        if !weekly {
            let started = h.send(
                "memory.organize",
                json!({"modelFingerprint":fp,
                "memoryVersion":before["data"]["memoryVersion"]}),
            );
            assert_eq!(started["memoryOrganization"]["running"], true);
            assert_eq!(
                started["agent"]["memoryOrganization"],
                started["memoryOrganization"]
            );
        }
        for _ in 0..4 {
            h.core.tick().unwrap();
            if h.host.calls.load(Ordering::SeqCst) > 0 {
                break;
            }
        }
        let after = h.core.snapshot().unwrap();
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 1, "weekly={weekly}");
        assert_eq!(
            before["data"]["memoryVersion"],
            after["data"]["memoryVersion"]
        );
        assert_eq!(before["agent"]["memories"], after["agent"]["memories"]);
        assert_eq!(
            after["agent"]["memorySuggestions"][0]["suggestedText"],
            "先给出结论，再解释原因。"
        );
        let (state, request) = h.host.observed.lock().unwrap().take().unwrap();
        assert_eq!(state["agent"]["organizationRequest"]["manual"], !weekly);
        let user: Value =
            serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
        assert_eq!(
            user,
            json!({"category":"preference","memories":[{"index":0,"text":"把判断放在回复开头。"},
            {"index":1,"text":"先说结论。"}]})
        );
        // The saved-model boundary rejects any other purpose even before
        // checking the (intentionally closed) live authorization callback.
        for purpose in [
            ModelPurpose::Default,
            ModelPurpose::Reply,
            ModelPurpose::Task,
            ModelPurpose::Review,
        ] {
            let result = h
                .host
                .worker
                .model
                .infer_for(request.clone(), purpose, || false)
                .await;
            assert_eq!(result.unwrap_err().kind, "protocol");
        }
    }
}

#[test]
fn manual_memory_organization_keeps_one_receipt_across_all_batches() {
    let mut h = Harness::new();
    h.prepare_inbox(false);
    h.send("agent.configure", json!({"enabled":false}));
    for i in 0..25 {
        h.send(
            "memory.save",
            json!({"chatId":CHAT,"category":"preference","text":format!("先说结论 {i}。{}", "具体说明。".repeat(60)),
            "expiresAtMs":null,"allowedChatIds":[CHAT]}),
        );
    }
    let before = h.core.snapshot().unwrap();
    let started = h.send(
        "memory.organize",
        json!({"modelFingerprint":"f".repeat(64),"memoryVersion":before["data"]["memoryVersion"]}),
    );
    let batches = started["memoryOrganization"]["batchCount"]
        .as_u64()
        .unwrap();
    assert!(batches > 1);
    for i in 0..batches {
        h.core.tick().unwrap();
        let (snapshot, request) = h.host.observed.lock().unwrap().take().unwrap();
        assert_eq!(snapshot["agent"]["organizationRequest"]["batchIndex"], i);
        assert_eq!(started["memoryOrganization"]["runId"], request.task_id);
    }
    let after = h.core.snapshot().unwrap();
    assert_eq!(after["agent"]["memoryOrganization"]["running"], false);
    assert!(after["agent"]["memoryOrganization"]["error"].is_null());
    assert_eq!(before["agent"]["memories"], after["agent"]["memories"]);
    assert_eq!(h.host.calls.load(Ordering::SeqCst) as u64, batches);
}

#[test]
fn short_answer_recheck_uses_the_native_reply_route_and_stops_for_approval() {
    let mut h = Harness::with_chat(
        false,
        json!({"chatId":CHAT,"chatType":"group","chatMode":"group","name":"合成测试群"}),
    );
    let grant = h.prepare_inbox(true);
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(
        json!({"messageId":"om_short_answer","chatId":CHAT,"msgType":"text",
            "text":"@_user_1 今天有限速吗？","mentionOpenIds":[OWNER],
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}),
    );
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let snapshot = h.core.snapshot().unwrap();
    let question = &snapshot["agent"]["tasks"][0];
    assert_eq!(question["questionKind"], "fact");
    assert_eq!(question["suggestions"][1], "没有");
    h.send(
        "tasks.inbox",
        json!({"action":"answer", "taskId":question["taskId"],
        "version":question["informationVersion"],"note":question["suggestions"][1]}),
    );
    h.core.tick().unwrap();
    let state = h.core.snapshot().unwrap();
    let approvals = vesivo_core::items(&state["agent"]["approvals"]);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 5);
    assert_eq!(state["agent"]["policies"][0]["usage"]["tokens"], 5 * 21);
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0]["status"], "pending");
    assert_eq!(
        approvals[0]["arguments"]["parentMessageId"],
        "om_short_answer"
    );
    assert_eq!(approvals[0]["arguments"]["text"], "今天没有限速。");
}

#[test]
fn real_core_focus_analysis_retries_and_draft_require_current_authority() {
    let mut h = Harness::with_chat(
        false,
        json!({"chatId":CHAT,"chatType":"group","chatMode":"group","name":"合成关注群"}),
    );
    let grant = h.prepare_inbox(true);
    let saved = h.send(
        "agent.focusSave",
        json!({"chatId":CHAT,"instruction":"留意延期","role":"","notify":false,
            "link":false,"until":null,"modelFingerprint":"f".repeat(64)}),
    );
    let rule = &saved["agent"]["focus"]["rules"][0];
    assert_eq!(rule["active"], true);
    assert!(rule.get("confirm").is_none());
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(
        json!({"messageId":"om_focus","chatId":CHAT,"msgType":"text","text":"紧急，发布延至明天",
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}),
    );
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let failed = h.core.snapshot().unwrap();
    assert_eq!(failed["agent"]["focus"]["rules"][0]["failed"], 1);
    let failure = &failed["agent"]["focus"]["rules"][0]["failure"];
    assert!(failure["diagnosticId"].is_string());
    assert!(failure.get("reference").is_none());
    assert_eq!(failure["reason"], "模型服务暂时不可用，请稍后重试。");
    let mut list = h.req("diagnostics.list", json!({}));
    list.expected_revision = None;
    let logs = h.send_request(list);
    let record = vesivo_core::items(&logs["records"])
        .iter()
        .find(|r| r["id"] == failure["diagnosticId"])
        .unwrap();
    assert_eq!(record["module"], "关注");
    assert_eq!(record["task"], "关注分析");
    assert_eq!(record["code"], "model_service");
    assert!(record["summary"].as_str().unwrap().contains("HTTP 503"));
    assert!(!record.to_string().contains("om_focus"));
    assert_eq!(failed["agent"]["approvals"], json!([]));
    h.host.now.fetch_add(300_000, Ordering::SeqCst);
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);

    h.send("agent.focusManage", json!({"chatId":CHAT,"action":"retry"}));
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
    let done = h.core.snapshot().unwrap();
    assert_eq!(done["agent"]["focus"]["rules"][0]["failed"], 0);
    assert!(done["agent"]["focus"]["rules"][0].get("failure").is_none());
    assert_eq!(done["agent"]["focus"]["rules"][0]["pending"], 0);
    assert_eq!(done["agent"]["approvals"], json!([]));
    let page = h.send(
        "agent.focusList",
        json!({"chatId":CHAT,"day":"","offset":0}),
    );
    let item = &page["items"][0];
    assert_eq!(item["sources"], json!(["om_focus"]));

    h.send(
        "agent.focusAction",
        json!({"itemId":item["itemId"],"version":item["version"],"action":"draft"}),
    );
    h.core.tick().unwrap();
    assert_eq!(h.host.decision_checks.load(Ordering::SeqCst), 1);
    assert_eq!(h.host.fact_checks.load(Ordering::SeqCst), 1);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 5);
    let snapshot = h.core.snapshot().unwrap();
    let approvals = &snapshot["agent"]["approvals"];
    assert_eq!(vesivo_core::items(approvals).len(), 1);
    assert_eq!(approvals[0]["status"], "pending");
    assert_eq!(approvals[0]["arguments"]["parentMessageId"], "om_focus");
    assert_eq!(approvals[0]["arguments"]["text"], "我来核对发布时间。");
}
#[test]
fn delegation_plan_routes_through_native_without_tools_or_dispatch() {
    let mut h = Harness::new();
    h.prepare_inbox(true);
    let out = h.send(
        "tasks.delegate",
        json!({"action":"plan","chatId":CHAT,"instruction":"帮我确认当前进展"}),
    );
    let id = &out["taskChange"]["taskId"];
    assert!(id.is_string());
    assert!(
        vesivo_core::items(&out["agent"]["tasks"])
            .iter()
            .all(|t| t["delegationAnalysis"].is_null() && t["delegationState"].is_null())
    );
    let t = h.send("tasks.get", json!({"taskId":id}));
    assert_eq!(t["status"], "waiting_owner");
    assert_eq!(t["delegation"]["stage"], "first");
    assert_eq!(t["delegation"]["draft"], "目前进展如何？");
    assert_eq!(t["delegation"]["confirmed"], false);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
    assert_eq!(h.send("tasks.work", json!({}))["total"], 1);
}
#[test]
fn completed_feedback_uses_the_task_model_without_any_reply_ticket() {
    let mut h = Harness::new();
    let grant = h.prepare_inbox(true);
    h.send(
        "agent.replies",
        json!({"scope":"mentioned","delivery":"review"}),
    );
    let out = h.send(
        "tasks.delegate",
        json!({"action":"plan","chatId":CHAT,
        "instruction":"先观察支付改造提测进度"}),
    );
    let id = &out["taskChange"]["taskId"];
    for action in ["confirm", "complete"] {
        let t = h.send("tasks.get", json!({"taskId":id}));
        h.send(
            "tasks.delegate",
            json!({"action":action,"taskId":id,"version":t["informationVersion"]}),
        );
    }
    let before = h.send("tasks.get", json!({"taskId":id}));
    assert_eq!(before["status"], "completed");
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(
        json!({"messageId":"om_payment_after","chatId":CHAT,"msgType":"text",
            "text":"支付改造提测后发现阻塞。","sender":{"type":"user","id":"ou_peer"},
            "createTimeMs":h.host.now()-100}),
    );
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    h.host.now.fetch_add(3000, Ordering::SeqCst);
    h.core.tick().unwrap();
    let updated = h.send("tasks.get", json!({"taskId":id}));
    assert_eq!(
        updated["delegation"]["feedback"]["state"], "blocked",
        "{updated}"
    );
    assert_eq!(updated["result"], before["result"]);
    assert_eq!(updated["status"], "completed");
    assert!(updated["delegationState"].is_null());
    let s = h.core.snapshot().unwrap();
    assert_eq!(s["agent"]["approvals"], json!([]));
    assert_eq!(s["agent"]["workCount"], 1);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn confirmed_observation_crosses_native_progress_boundary_but_never_approves_first_contact() {
    let mut h = Harness::new();
    let grant = h.prepare_inbox(true);
    let out = h.send(
        "tasks.delegate",
        json!({"action":"plan","chatId":CHAT,"instruction":"先观察支付改造提测进度"}),
    );
    let id = &out["taskChange"]["taskId"];
    let t = h.send("tasks.get", json!({"taskId":id}));
    assert_eq!(t["delegation"]["stage"], "observe");
    h.send(
        "tasks.delegate",
        json!({"action":"confirm","taskId":id,"version":t["informationVersion"]}),
    );
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(
        json!({"messageId":"om_payment","chatId":CHAT,"msgType":"text","text":"支付改造提测可能延期。",
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}));
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    h.host.now.fetch_add(3000, Ordering::SeqCst);
    h.core.tick().unwrap();
    let updated = h.send("tasks.get", json!({"taskId":id}));
    assert_eq!(updated["status"], "waiting_owner", "{updated}");
    assert_eq!(updated["delegation"]["stage"], "first");
    assert_eq!(updated["delegation"]["confirmed"], true);
    assert_eq!(
        updated["delegation"]["draft"],
        "目前卡在哪里，什么时候可以提测？"
    );
    assert_eq!(
        updated["delegation"]["events"][0]["messageId"],
        "om_payment"
    );
    assert!(updated["delegationState"].is_null() && updated["delegationDelivery"].is_null());
    let snap = h.core.snapshot().unwrap();
    assert_eq!(snap["agent"]["approvals"], json!([]));
    assert_eq!(snap["agent"]["workCount"], 1);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
}
#[test]
fn group_participation_and_progress_share_the_bound_task_model_without_reply_authority() {
    let mut h = Harness::with_chat(
        false,
        json!({"chatId":CHAT,"chatType":"group","chatMode":"group","name":"项目组"}),
    );
    let grant = h.prepare_inbox(true);
    h.send("agent.takeover", json!({"chatId":CHAT,"takenOver":true}));
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    *h.host.messages.lock().unwrap() = vec![
        json!({"messageId":"om_problem","chatId":CHAT,"msgType":"text","text":"导出功能有问题，正在修复。",
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-200}),
        json!({"messageId":"om_watch","chatId":CHAT,"msgType":"text","text":"等修好了我再复测。",
            "sender":{"type":"user","id":OWNER},"createTimeMs":h.host.now()-100}),
    ];
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    h.host.now.fetch_add(6000, Ordering::SeqCst);
    h.core.tick().unwrap();
    let original = h.send("tasks.work", json!({}))["tasks"][0].clone();
    assert_eq!(original["participation"], "waiting");
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(json!({"messageId":"om_fixed","chatId":CHAT,"msgType":"text",
        "parentId":"om_watch","text":"已经修复，可以验证了。","sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}));
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.core.tick().unwrap();
    let current = h.send("tasks.work", json!({}))["tasks"][0].clone();
    assert_eq!(current["taskId"], original["taskId"]);
    assert_eq!(current["participation"], "progress");
    assert_eq!(current["lastProgress"], "已经修复，可以验证了。");
    let summary = h.core.snapshot().unwrap()["agent"]["overview"].clone();
    assert_eq!(summary["openCount"], 1);
    assert_eq!(summary["participationPending"], 1);
    let receipt=h.send("tasks.local",json!({"action":"dismissProgress","taskId":current["taskId"],"version":current["localVersion"]}));
    let waiting = h.send("tasks.work", json!({}))["tasks"][0].clone();
    assert_eq!(waiting["participation"], "waiting");
    assert_eq!(waiting["contextMessageIds"], original["contextMessageIds"]);
    assert!(h.core.snapshot().unwrap()["agent"]["overview"]["participationPending"].is_null());
    h.send(
        "tasks.local",
        json!({"action":"undo","changeId":receipt["taskChange"]["changeId"]}),
    );
    let t = h.send("tasks.work", json!({}))["tasks"][0].clone();
    assert_eq!(t, current);
    h.send(
        "tasks.local",
        json!({"action":"accept","taskId":t["taskId"],"version":t["localVersion"]}),
    );
    let snap = h.core.snapshot().unwrap();
    assert_eq!(
        snap["agent"]["overview"]["upcoming"][0]["participation"],
        "action"
    );
    assert_eq!(snap["agent"]["approvals"], json!([]));
    assert_eq!(snap["agent"]["workCount"], 1);
    assert_eq!(snap["agent"]["policies"][0]["usage"]["tokens"], 114);
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn real_core_task_extraction_uses_task_route_and_never_a_reply_or_learning_ticket() {
    check_extraction(Harness::new());
}
#[test]
fn bearer_task_extraction_uses_the_same_task_route() {
    check_extraction(Harness::with_bearer(true));
}
fn check_extraction(mut h: Harness) {
    let grant = h.prepare_inbox(true);
    assert_eq!(
        h.core.snapshot().unwrap()["agent"]["taskExtraction"]["grantId"],
        grant
    );
    h.send("agent.takeover", json!({"chatId":CHAT,"takenOver":true}));
    h.host.now.fetch_add(31000, Ordering::SeqCst);
    *h.host.messages.lock().unwrap() = vec![
        json!({"messageId":"om_ask","chatId":CHAT,"msgType":"text","text":"明天能带上收据吗？",
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-200}),
        json!({"messageId":"om_ok","chatId":CHAT,"msgType":"text","text":"好，我给你带过去",
            "sender":{"type":"user","id":OWNER},"createTimeMs":h.host.now()-100}),
    ];
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 0);
    h.host.now.fetch_add(6000, Ordering::SeqCst);
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
    let snap = h.core.snapshot().unwrap();
    assert_eq!(snap["agent"]["approvals"], json!([]));
    assert_eq!(snap["agent"]["workCount"], 1);
    assert_eq!(snap["agent"]["policies"][0]["usage"]["tokens"], 57);
    let tasks = h.send("tasks.work", json!({}));
    assert_eq!(tasks["tasks"][0]["title"], "带上收据");
    assert_eq!(tasks["tasks"][0]["localOnly"], true);
    assert_eq!(tasks["tasks"][0]["instruction"], "好，我给你带过去");
    h.host.now.fetch_add(31000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().push(json!({
        "messageId":"om_delivered","chatId":CHAT,"msgType":"text","text":"已经交给你了。",
        "parentId":"om_ask","rootId":"om_ask","sender":{"type":"user","id":OWNER},
        "createTimeMs":h.host.now()-100
    }));
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    h.host.now.fetch_add(6000, Ordering::SeqCst);
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
    let snap = h.core.snapshot().unwrap();
    assert_eq!(snap["agent"]["approvals"], json!([]));
    assert_eq!(snap["agent"]["workCount"], 1);
    assert_eq!(snap["agent"]["overview"]["openCount"], 0);
    assert_eq!(snap["agent"]["policies"][0]["usage"]["tokens"], 114);
    let done = h.send("tasks.get", json!({"taskId":tasks["tasks"][0]["taskId"]}));
    assert_eq!(done["status"], "completed");
    assert_eq!(done["instruction"], "好，我给你带过去");
    assert_eq!(
        done["result"]["evidence"]["messageIds"],
        json!(["om_delivered"])
    );
    assert_eq!(done["sourceMessages"][2]["text"], "已经交给你了。");
}

#[test]
fn real_core_keeps_caption_and_the_bound_reaction_on_both_model_routes() {
    for bearer in [false, true] {
        let mut h = Harness::with_bearer(bearer);
        let grant = h.prepare_inbox(true);
        h.host.now.fetch_add(31000, Ordering::SeqCst);
        *h.host.messages.lock().unwrap() = vec![
            json!({"messageId":"om_caption","chatId":CHAT,"msgType":"post",
                "richText":"[图片] 按上次的方案放行吗？","imageKeys":["img_caption_private"],
                "sender":{"type":"user","id":OWNER},"createTimeMs":h.host.now()-200}),
            json!({"messageId":"om_reaction_answer","chatId":CHAT,"msgType":"text","text":"可以呀",
                "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}),
        ];
        h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
        h.core.tick().unwrap();
        let snap = h.core.snapshot().unwrap();
        assert_eq!(h.host.decision_checks.load(Ordering::SeqCst), 1);
        assert_eq!(h.host.fact_checks.load(Ordering::SeqCst), 0);
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 2);
        assert_eq!(snap["agent"]["approvals"], json!([]));
        assert_eq!(snap["agent"]["tasks"][0]["status"], "cancelled");
        assert_eq!(snap["agent"]["policies"][0]["usage"]["tokens"], 21 + 42);
        assert!(!snap.to_string().contains("ownerReactions"));

        h.host.now.fetch_add(31_000, Ordering::SeqCst);
        h.host.messages.lock().unwrap().push(json!({"messageId":"om_reaction_target","chatId":CHAT,
            "msgType":"text","text":"改好了","sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-100}));
        h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
        h.core.tick().unwrap();
        let snap = h.core.snapshot().unwrap();
        let a = &snap["agent"]["approvals"][0];
        assert_eq!(a["toolName"], "messages_react");
        assert_eq!(a["arguments"]["emojiType"], "OK");
        assert_eq!(h.host.reaction_at.load(Ordering::SeqCst), 0);
        h.send(
            "approvals.decide",
            json!({"approvalId":a["approvalId"],"decision":"approve"}),
        );
        h.core.tick().unwrap();
        let snap = h.core.snapshot().unwrap();
        assert_eq!(snap["agent"]["approvals"], json!([]));
        assert_eq!(
            snap["agent"]["tasks"][0]["status"], "completed",
            "{}",
            snap["agent"]["tasks"][0]
        );
        assert_ne!(h.host.reaction_at.load(Ordering::SeqCst), 0);
        assert_eq!(h.host.decision_checks.load(Ordering::SeqCst), 2);
        assert_eq!(h.host.fact_checks.load(Ordering::SeqCst), 1);
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 5);
    }
}

#[test]
fn vision_real_core_allows_only_scoped_observations_before_one_synthesis() {
    check_scoped_vision(Harness::new());
}
#[test]
fn bearer_vision_preserves_scoped_observations_and_draft_approval() {
    check_scoped_vision(Harness::with_bearer(true));
}
fn check_scoped_vision(mut h: Harness) {
    let grant = h.prepare_inbox(true);
    h.host.now.fetch_add(31000, Ordering::SeqCst);
    *h.host.messages.lock().unwrap() = vec![
        json!({"messageId":"om_stack","chatId":CHAT,"msgType":"post",
        "richText":"对比一下[图片]和[图片]","imageKeys":["img_first","img_second"],
        "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-200}),
    ];
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let snapshot = h.core.snapshot().unwrap();
    assert_eq!(h.host.decision_checks.load(Ordering::SeqCst), 2);
    assert_eq!(h.host.fact_checks.load(Ordering::SeqCst), 1);
    assert_eq!(
        h.host.calls.load(Ordering::SeqCst),
        2 + 4 + 1,
        "{}",
        snapshot["agent"]["tasks"]
    );
    assert_eq!(snapshot["agent"]["approvals"].as_array().unwrap().len(), 1);
    let approval = &snapshot["agent"]["approvals"][0];
    assert_eq!(approval["arguments"]["parentMessageId"], "om_stack");
    assert_eq!(approval["arguments"]["text"], "总量增加 3。");
    assert!(!snapshot.to_string().contains("第一张为 12"));
}
#[test]
fn learning_images_require_a_bound_selection_or_an_opted_in_sample() {
    for (selected, scheduled) in [(true, false), (false, false), (false, true)] {
        let mut h = Harness::new();
        let now = h.host.now.load(Ordering::SeqCst);
        if scheduled {
            h.host.now.store(now - 2 * 86_400_000, Ordering::SeqCst);
        }
        let grant = h.prepare_inbox(scheduled);
        let fp = "f".repeat(64);
        if !selected {
            h.send(
                "agent.learning",
                json!({"enabled":true,"includeImages":true,"scheduled":scheduled,"weekly":false,
                "hour":22,"weekDay":0,"modelFingerprint":fp}),
            );
        }
        h.send("agent.configure", json!({"enabled":false}));
        h.host.now.fetch_add(31_000, Ordering::SeqCst);
        let at = h.host.now() - 200;
        h.host.messages.lock().unwrap().extend([
            json!({"messageId":"om_photo","chatId":CHAT,"msgType":"image","imageKeys":["img_private_fixture"],
                "sender":{"type":"user","id":"ou_peer"},"createTimeMs":at}),
            json!({"messageId":"om_reply","chatId":CHAT,"msgType":"text","parentId":"om_photo",
                "text":"可以切换模型作对照，原因还有待确认。","sender":{"type":"user","id":OWNER},"createTimeMs":at+100}),
        ]);
        h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
        h.core.tick().unwrap();
        let mut params = json!({"modelFingerprint":fp});
        if selected {
            let page = h.send(
                "data.messages",
                json!({"chatId":CHAT,"summary":{"mode":"topic"}}),
            );
            let photo = &page["messages"][0];
            assert_eq!(photo["imageCount"], 1);
            params["selection"] = json!({"id":"picked","chatId":CHAT,"scope":page["scope"],"grantId":grant,
                "samples":[{"id":photo["messageId"],"hash":photo["hash"],"imageCount":1,"imageHash":photo["imageHash"]}]});
        } else {
            let snapshot = h.core.snapshot().unwrap();
            params["confirmation"] = snapshot["agent"]["learning"]["confirmation"].clone();
            assert!(snapshot["agent"]["learning"]["manualPlan"][0]["imagePlanHash"].is_string());
        }
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 0);
        if scheduled {
            h.host.now.store(now, Ordering::SeqCst);
            h.send("agent.configure", json!({"enabled":true}));
        } else {
            h.send("agent.learnNow", params);
        }
        h.core.tick().unwrap();
        let snapshot = h.core.snapshot().unwrap();
        assert_eq!(
            h.host.calls.load(Ordering::SeqCst),
            1,
            "{}",
            snapshot["agent"]["learning"]
        );
        let (state, request) = h.host.observed.lock().unwrap().take().unwrap();
        assert_eq!(state["agent"]["tasks"][0]["learning"]["manual"], !scheduled);
        assert!(!h.host.worker.model_allowed(&request));
        assert_eq!(snapshot["agent"]["learning"]["running"], false);
        assert_eq!(snapshot["agent"]["learning"]["ready"], 0);
        assert!(h.host.worker.manual_summary.lock().unwrap().is_none());
        assert!(
            snapshot["agent"]["approvals"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn vision_real_core_snapshot_authorizes_only_the_bound_image_and_returns_a_review() {
    let mut h = Harness::new();
    let grant = h.prepare_inbox(true);
    h.host.now.fetch_add(31000, Ordering::SeqCst);
    let row = |id: &str, offset: i64| {
        json!({"messageId":id,"chatId":CHAT,"msgType":"text",
        "sender":{"type":"user","id":"ou_peer"},"createTimeMs":h.host.now()-offset})
    };
    let mut first = row("om_before", 300);
    first["text"] = json!("看一下这张图");
    let mut photo = row("om_photo", 200);
    photo["msgType"] = json!("image");
    photo["imageKeys"] = json!(["img_private_fixture"]);
    let mut end = row("om_after", 100);
    end["text"] = json!("几点开始？");
    *h.host.messages.lock().unwrap() = vec![first, photo, end];
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let snapshot = h.core.snapshot().unwrap();
    assert_eq!(h.host.decision_checks.load(Ordering::SeqCst), 1);
    assert_eq!(h.host.fact_checks.load(Ordering::SeqCst), 1);
    assert_eq!(
        h.host.calls.load(Ordering::SeqCst),
        1 + 1 + 1,
        "{}",
        snapshot["agent"]["tasks"]
    );
    let a = &snapshot["agent"]["approvals"][0];
    assert_eq!(a["status"], "pending", "{a}");
    assert_eq!(a["arguments"]["parentMessageId"], "om_after");
    assert_eq!(a["arguments"]["text"], "图上标注的是下午三点。");
    let prior = h.host.observed.lock().unwrap().take().unwrap().1;
    assert!(!h.host.worker.model_allowed(&prior));
}
#[test]
fn conversation_summary_binds_one_use_to_exact_selection_even_with_learning_off() {
    for (active, read_only_again, bearer) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
    ] {
        let mut h = Harness::with_bearer(bearer);
        h.prepare(active);
        let selected = if read_only_again {
            let old = h.core.snapshot().unwrap()["readGrants"][0]["grantId"].clone();
            h.send("agent.configure", json!({"enabled":false}));
            h.send("reading.revoke", json!({"grantId":old}));
            let snapshot = h.send(
                "reading.inbox",
                json!({"confirm":true,"drafts":false,"modelFingerprint":null}),
            );
            let grant = &snapshot["readGrants"][0]["grantId"];
            h.host.now.fetch_add(31000, Ordering::SeqCst);
            h.host.messages.lock().unwrap().push(
                json!({"messageId":"om_new","chatId":CHAT,"msgType":"text","text":"仅用于合成学习测试",
                "sender":{"type":"user","id":OWNER},"createTimeMs":h.host.now()-100}));
            h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
            h.core.tick().unwrap();
            "om_new"
        } else {
            "om_test"
        };
        h.send(
            "agent.learning",
            json!({"enabled":false,"hour":22,"weekDay":0,"modelFingerprint":null}),
        );
        let page = h.send(
            "data.messages",
            json!({"chatId":CHAT,"summary":{"mode":"topic"}}),
        );
        let m = &page["messages"][0];
        assert_eq!(page["total"], 1);
        assert_eq!(m["messageId"], selected);
        let params = json!({"modelFingerprint":page["modelFingerprint"],"selection":{"id":"local-selection","chatId":CHAT,"scope":page["scope"],"grantId":page["grantId"],"samples":[{"id":m["messageId"],"hash":m["hash"]}]}});
        for rejected in ["auto", "knowledge", "experience", "preference"] {
            let mut bad = params.clone();
            bad["selection"]["category"] = json!(rejected);
            assert!(
                ManualSummary::request(&h.req("agent.learnNow", bad), &h.core.snapshot().unwrap())
                    .is_none()
            );
        }
        let mut bad = params.clone();
        bad["selection"]["extra"] = json!("unreviewed");
        assert!(
            ManualSummary::request(&h.req("agent.learnNow", bad), &h.core.snapshot().unwrap())
                .is_none()
        );
        let receipt = h.send("agent.learnNow", params);
        assert_eq!(receipt["agent"]["learning"]["running"], true);
        h.core.tick().unwrap();
        h.core.tick().unwrap();
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
        let view = h.core.snapshot().unwrap();
        let cfg = &view["agent"]["learning"];
        assert_eq!(cfg["enabled"], false);
        assert_eq!(cfg["conversation"]["status"], "completed", "{cfg}");
        assert_eq!(view["data"]["memoryCount"], 0);
        assert_eq!(view["data"]["proposalCount"], 1);
        let proposals = cfg["conversation"]["proposals"].as_array().unwrap();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0]["category"], "knowledge");
        assert_eq!(proposals[0]["indices"], json!([0]));
        let note = h.send(
            "memory.list",
            json!({"section":"proposal","memoryId":proposals[0]["memoryId"]}),
        );
        assert_eq!(note["source"]["messageIds"], json!([selected]));
        assert_eq!(note["category"], "knowledge");
        assert_eq!(note["pending"], true);
        assert_eq!(note["allowedChatIds"], json!([CHAT]));
    }
}
#[test]
fn one_selected_summary_yields_two_separately_reviewable_notes_with_distinct_evidence() {
    let mut h = Harness::new();
    let grant = h.prepare_inbox(false);
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    let at = h.host.now() - 300;
    let rule = "测试时只能使用合成数据。";
    let preference = "我希望回复时先说结论。";
    h.host.messages.lock().unwrap().extend([
        json!({"messageId":"om_rule","chatId":CHAT,"msgType":"text","text":rule,
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":at}),
        json!({"messageId":"om_skip","chatId":CHAT,"msgType":"text","text":"未勾选的另一条消息",
            "sender":{"type":"user","id":"ou_peer"},"createTimeMs":at+100}),
        json!({"messageId":"om_preference","chatId":CHAT,"msgType":"text","text":preference,
            "sender":{"type":"user","id":OWNER},"createTimeMs":at+200}),
    ]);
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let page = h.send(
        "data.messages",
        json!({"chatId":CHAT,"summary":{"mode":"topic"}}),
    );
    assert_eq!(page["total"], 3);
    let samples = [0usize, 2].map(|i| {
        let m = &page["messages"][i];
        json!({"id":m["messageId"],"hash":m["hash"]})
    });
    let click = h.req("agent.learnNow", json!({
        "modelFingerprint":page["modelFingerprint"],
        "selection":{"id":"dual","chatId":CHAT,"scope":page["scope"],"grantId":grant,"samples":samples}
    }));
    let initial = h.core.snapshot().unwrap();
    for (path, bad) in [
        ("/modelFingerprint", json!("a".repeat(64))),
        ("/selection/chatId", json!("oc_other")),
        ("/selection/grantId", json!("other-grant")),
    ] {
        let mut changed = click.clone();
        *changed.params.pointer_mut(path).unwrap() = bad;
        assert!(
            ManualSummary::request(&changed, &initial).is_none(),
            "{path}"
        );
    }
    let receipt = h.send_request(click.clone());
    let accepted = h.core.snapshot().unwrap();
    let proof = json!({"requestId":click.request_id,"ok":true,"revision":receipt["revision"],"data":accepted});
    assert!(
        ManualSummary::request(&click, &initial)
            .unwrap()
            .accept(&proof)
    );
    for (path, bad) in [
        ("/selection/scope", json!("0".repeat(64))),
        ("/selection/samples/1/id", json!("om_skip")),
        (
            "/selection/samples/1/hash",
            page["messages"][1]["hash"].clone(),
        ),
    ] {
        let mut changed = click.clone();
        *changed.params.pointer_mut(path).unwrap() = bad;
        assert!(
            !ManualSummary::request(&changed, &initial)
                .unwrap()
                .accept(&proof),
            "{path}"
        );
    }
    h.core.tick().unwrap();
    h.core.tick().unwrap();
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
    let (_, request) = h.host.observed.lock().unwrap().take().unwrap();
    assert_eq!(request.chat_id, CHAT);
    assert_eq!(request.model_fingerprint, page["modelFingerprint"]);
    let input: Value =
        serde_json::from_str(request.messages[1].content.as_deref().unwrap()).unwrap();
    assert_eq!(
        input,
        json!({"messages":[
            {"speaker":"对方","time":at,"text":rule,"index":0},
            {"speaker":"本人","time":at+200,"text":preference,"index":1}
        ]})
    );
    let state = h.core.snapshot().unwrap();
    assert_eq!(state["data"]["proposalCount"], 2);
    assert_eq!(state["data"]["memoryCount"], 0);
    let notes = &state["agent"]["learning"]["conversation"]["proposals"];
    assert_eq!(notes.as_array().unwrap().len(), 2);
    assert_ne!(notes[0]["memoryId"], notes[1]["memoryId"]);
    for (i, (category, source)) in [("knowledge", "om_rule"), ("preference", "om_preference")]
        .into_iter()
        .enumerate()
    {
        let id = &notes[i]["memoryId"];
        assert_eq!(
            notes[i],
            json!({"memoryId":id,"category":category,"indices":[i]})
        );
        let note = h.send("memory.list", json!({"section":"proposal","memoryId":id}));
        assert_eq!(note["source"]["messageIds"], json!([source]));
        assert_eq!(note["category"], category);
        assert_eq!(note["pending"], true);
        assert_eq!(note["chatId"], CHAT);
        assert_eq!(note["scope"], "chat");
        assert_eq!(note["allowedChatIds"], json!([CHAT]));
        h.send("memory.manage", json!({"memoryId":id,"action":"confirm"}));
        let current = h.core.snapshot().unwrap();
        assert_eq!(current["data"]["memoryCount"], i + 1);
        assert_eq!(current["data"]["proposalCount"], 1 - i);
    }
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
}
#[test]
fn one_click_runs_each_authorized_batch_once_even_with_autonomous_work_disabled() {
    let mut h = Harness::new();
    let mut params = h.prepare(false);
    h.send("memory.save",json!({"chatId":CHAT,"category":"preference","text":"回复简洁","expiresAtMs":null,"allowedChatIds":[CHAT]}));
    let grant = h.core.snapshot().unwrap()["readGrants"][0]["grantId"].clone();
    h.host.now.fetch_add(31_000, Ordering::SeqCst);
    h.host.messages.lock().unwrap().extend((0..50).map(|i|
        json!({"messageId":format!("om_batch_{i}"),"chatId":CHAT,"msgType":"text","text":format!("实际回复 {i}"),
            "sender":{"type":"user","id":OWNER},"createTimeMs":h.host.now()-100+i})));
    h.send("reading.run", json!({"grantId":grant,"chatId":CHAT}));
    h.core.tick().unwrap();
    let state = h.core.snapshot().unwrap();
    let learning = &state["agent"]["learning"];
    assert_eq!(learning["manualCount"], 51);
    assert_ne!(params["confirmation"], learning["confirmation"]);
    assert!(ManualSummary::request(&h.req("agent.learnNow", params.clone()), &state).is_none());
    params["confirmation"] = learning["confirmation"].clone();
    let mut changed = state.clone();
    changed["agent"]["learning"]["manualPlan"][1]["binding"] = json!("f".repeat(64));
    assert!(ManualSummary::request(&h.req("agent.learnNow", params.clone()), &changed).is_none());
    let receipt = h.send("agent.learnNow", params);
    assert!(receipt.pointer("/agent/learning/manualPlan").is_none());
    for (count, remaining) in [(1, 25), (2, 0)] {
        h.core.tick().unwrap();
        let view = h.core.snapshot().unwrap();
        assert_eq!(h.host.calls.load(Ordering::SeqCst), count);
        assert_eq!(view["agent"]["learning"]["ready"], remaining);
        assert_eq!(view["agent"]["learning"]["running"], remaining != 0);
        assert_eq!(view["agent"]["learning"]["last"]["count"], 51 - remaining);
        assert_eq!(view["agent"]["enabled"], false);
    }
    assert!(h.host.worker.manual_summary.lock().unwrap().is_none());
}

#[test]
fn manual_summary_survives_an_unrelated_inbox_refresh_before_the_click_arrives() {
    for active in [false, true] {
        let mut h = Harness::new();
        let params = h.prepare(active);
        if active {
            h.send("agent.configure", json!({"enabled":false}));
        }
        let click = h.req("agent.learnNow", params);
        h.host.now.fetch_add(31_000, Ordering::SeqCst);
        h.core.tick().unwrap();
        let latest = h.core.snapshot().unwrap();
        assert!(latest["revision"].as_u64() > click.expected_revision);
        assert_eq!(latest["agent"]["learning"]["manualCount"], 1);
        let mut missing = latest.clone();
        missing["agent"]["learning"]
            .as_object_mut()
            .unwrap()
            .remove("manualSinceRevision");
        assert!(ManualSummary::request(&click, &missing).is_none());
        let mut future = click.clone();
        future.expected_revision = Some(latest["revision"].as_u64().unwrap() + 1);
        assert!(ManualSummary::request(&future, &latest).is_none());
        assert!(ManualSummary::request(&click, &latest).is_some());
        let receipt = h.send_request(click);
        assert_eq!(receipt["agent"]["learning"]["running"], true);
        h.core.tick().unwrap();
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
        let done = h.core.snapshot().unwrap();
        assert_eq!(done["agent"]["enabled"], false);
        assert_eq!(done["agent"]["learning"]["ready"], 0);
    }
}

#[test]
fn one_time_manual_summary_routes_with_or_without_an_existing_draft_policy() {
    for active in [false, true] {
        let mut h = Harness::new();
        let params = h.prepare(active);
        let receipt = h.send("agent.learnNow", params);
        assert_eq!(receipt["agent"]["learning"]["running"], true);
        assert!(
            h.host
                .worker
                .manual_summary
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|m| m.batch.is_object())
        );
        h.core.tick().unwrap();
        assert_eq!(h.host.calls.load(Ordering::SeqCst), 1);
        let s = h.core.snapshot().unwrap();
        assert_eq!(s["agent"]["learning"]["ready"], 0);
        assert_eq!(s["agent"]["learning"]["last"]["count"], 1);
        assert_eq!(s["agent"]["enabled"], active);
        assert!(h.host.worker.manual_summary.lock().unwrap().is_none());
    }
}

#[test]
fn changed_scope_failed_or_replayed_receipt_and_timeout_do_not_grant_inference() {
    let mut h = Harness::new();
    let params = h.prepare(false);
    let request = h.req("agent.learnNow", params.clone());
    let worker = &h.host.worker;
    let mut bad = request.clone();
    bad.params["confirmation"] = json!("f".repeat(64));
    assert!(worker.request_manual_summary(&bad).is_err());
    bad = request.clone();
    bad.expected_revision = Some(0);
    assert!(worker.request_manual_summary(&bad).is_err());
    bad = request.clone();
    bad.params["ignorePolicy"] = json!(true);
    assert!(worker.request_manual_summary(&bad).is_err());
    worker.request_manual_summary(&request).unwrap();
    let initial = worker.model_context.lock().unwrap().clone();
    worker.acknowledge_summary(
        &request.request_id,
        &json!({"ok":false,"requestId":request.request_id}),
    );
    assert!(worker.manual_summary.lock().unwrap().is_none());
    worker.request_manual_summary(&request).unwrap();
    let mut duplicate =
        json!({"ok":true,"requestId":request.request_id,"duplicate":true,"data":initial});
    worker.acknowledge_summary(&request.request_id, &duplicate);
    assert!(worker.manual_summary.lock().unwrap().is_none());
    duplicate["duplicate"] = json!(false);
    worker.request_manual_summary(&request).unwrap();
    worker.acknowledge_summary(&request.request_id, &duplicate);
    assert!(worker.manual_summary.lock().unwrap().is_none());
    worker.request_manual_summary(&request).unwrap();
    assert!(worker.request_manual_summary(&request).is_err());
    worker
        .manual_summary
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .expires = Instant::now();
    worker.update_credential_context(&initial);
    assert!(worker.manual_summary.lock().unwrap().is_none());
    let receipt = h.send("agent.learnNow", params);
    assert!(receipt.pointer("/agent/learning/manualRequest").is_none());
    let accepted = h.host.worker.model_context.lock().unwrap().clone();
    assert!(accepted["agent"]["learning"]["manualRequest"].is_object());
    let mut proof = json!({"requestId":request.request_id,"ok":true,"revision":receipt["revision"],"data":accepted});
    assert!(
        ManualSummary::request(&request, &initial)
            .unwrap()
            .accept(&proof)
    );
    let mut changed = proof.clone();
    changed["data"]["agent"]["learning"]["manualRequest"]["binding"] = json!("0".repeat(64));
    assert!(
        !ManualSummary::request(&request, &initial)
            .unwrap()
            .accept(&changed)
    );
    let worker = &h.host.worker;
    assert!(worker.manual_summary.lock().unwrap().is_some());
    for (path, bad) in [
        ("/runtime/paused", json!(true)),
        ("/runtime/sleeping", json!(true)),
        ("/connection/identityState", json!("unverified")),
        ("/connection/refresh/tokenType", json!("Bearer")),
        ("/connection/sessionId", json!("another-session")),
        ("/connection/accountAlias", json!("account-other")),
        ("/agent/modelFingerprint", json!("a".repeat(64))),
        ("/agent/learning/generation", json!("other")),
        ("/agent/learning/enabled", json!(false)),
        ("/agent/learning/running", json!(false)),
        ("/chats/0/permissionRevision", json!(789)),
        ("/chats/0/paused", json!(true)),
        ("/chats/0/selected", json!(false)),
        ("/chats/0/readMode", json!("off")),
        ("/readGrants/0/decision", json!("revoked")),
        ("/readGrants/0/chatIds", json!([])),
        ("/readGrants/0/expiresAtMs", json!(1)),
        ("/readGrants/0/maxWindowsPerChat", json!(1)),
    ] {
        let mut state = accepted.clone();
        *state.pointer_mut(path).unwrap() = bad;
        let ticket = worker.manual_summary.lock().unwrap();
        assert!(!ticket.as_ref().unwrap().scope(&state), "accepted {path}");
    }
    proof["duplicate"] = json!(true);
    assert!(
        !ManualSummary::request(&request, &initial)
            .unwrap()
            .accept(&proof)
    );
    worker.reader_closed();
    assert!(worker.manual_summary.lock().unwrap().is_none());
    assert_eq!(h.host.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn scheduled_learning_and_focus_never_inherit_a_manual_exception() {
    let mut h = Harness::new();
    let params = h.prepare(true);
    h.send("agent.learnNow", params);
    h.core.tick().unwrap();
    let (mut s, mut r) = h.host.observed.lock().unwrap().take().unwrap();
    let worker = &h.host.worker;
    let policy = &s["agent"]["policies"][0];
    r.policy_id = policy["policyId"].as_str().unwrap().into();
    r.policy_version = policy["version"].as_u64().unwrap();
    let candidates = s["agent"]["tasks"].as_array_mut().unwrap();
    let i = candidates
        .iter()
        .position(|t| t["taskId"] == r.task_id)
        .unwrap();
    candidates[i]["businessKey"] = json!("learning:synthetic");
    candidates[i]["learning"]["manual"] = json!(false);
    s["agent"]["learning"]["scheduled"] = json!(true);
    let allowed = |state: &Value, request: &ModelRequest| {
        *worker.model_context.lock().unwrap() = state.clone();
        worker.model_allowed(request)
    };
    assert!(allowed(&s, &r));
    for (pointer, value) in [
        ("/agent/enabled", json!(false)),
        ("/agent/learning/scheduled", json!(false)),
        ("/agent/learning/generation", json!("other")),
        ("/readGrants/0/decision", json!("revoked")),
        ("/agent/policies/0/takenOver", json!(true)),
        ("/agent/policies/0/readGrantId", json!("other")),
    ] {
        let mut other = s.clone();
        *other.pointer_mut(pointer).unwrap() = value;
        if pointer.ends_with("takenOver") {
            // Read-only learning remains allowed during a handoff.
            assert!(allowed(&other, &r));
        } else {
            assert!(!allowed(&other, &r), "{pointer}");
        }
    }
    let mut write = r.clone();
    write.tools[0].name = "messages_reply".into();
    assert!(!allowed(&s, &write));
    s["agent"]["tasks"][i]["learning"] = Value::Null;
    s["agent"]["tasks"][i]["businessKey"] = json!("focus-analysis:synthetic");
    s["agent"]["tasks"][i]["focusAnalysis"] = json!("rule-1");
    s["agent"]["policies"][0]["takenOver"] = json!(false);
    s["chats"][0]["takenOver"] = json!(false);
    s["chats"][0]["chatType"] = json!("group");
    s["agent"]["focus"]["rules"] = json!([{"chatId":CHAT,"ruleId":"rule-1","active":true,
        "modelFingerprint":r.model_fingerprint,"until":null}]);
    assert!(allowed(&s, &r));
    assert!(!allowed(&s, &write));
    s["agent"]["policies"][0]["takenOver"] = json!(true);
    s["chats"][0]["takenOver"] = json!(true);
    assert!(allowed(&s, &r));
    assert!(!allowed(&s, &write));
    let mut draft = s.clone();
    draft["agent"]["tasks"][i]["businessKey"] = json!("focus-reply:synthetic");
    draft["agent"]["tasks"][i]["focusDraft"] = json!({"ruleId":"rule-1"});
    draft["agent"]["tasks"][i]["focusAnalysis"] = Value::Null;
    assert!(!allowed(&draft, &write));
    assert!(!allowed(&draft, &r));
    let mut delegated = s.clone();
    let task = &mut delegated["agent"]["tasks"][i];
    task["businessKey"] = json!("owner:synthetic");
    task["source"] = json!({"type":"owner_gui"});
    task["focusAnalysis"] = Value::Null;
    assert!(allowed(&delegated, &r));
    assert!(!allowed(&delegated, &write));
    let mut revoked = delegated.clone();
    revoked["readGrants"][0]["decision"] = json!("revoked");
    assert!(!allowed(&revoked, &r));
    delegated["agent"]["tasks"][i]["source"]["type"] = json!("message");
    assert!(!allowed(&delegated, &r));
    delegated["agent"]["tasks"][i]["businessKey"] = json!("review:synthetic");
    delegated["agent"]["tasks"][i]["review"] = json!({"messageId":"om_example"});
    assert!(allowed(&delegated, &r));
    assert!(!allowed(&delegated, &write));
    let mut refused = s.clone();
    refused["agent"]["focus"]["rules"][0]["confirm"] = json!(false);
    assert!(!allowed(&refused, &r));
    for (pointer, value) in [
        ("/runtime/paused", json!(true)),
        ("/agent/policies/0/modelConsent", json!(false)),
        ("/agent/focus/rules/0/modelFingerprint", json!("other")),
        ("/agent/focus/rules/0/active", json!(false)),
        ("/agent/focus/rules/0/until", json!(1)),
        ("/agent/focus/rules/0/ruleId", json!("other")),
        ("/readGrants/0/chatIds", json!([])),
        ("/readGrants/0/decision", json!("revoked")),
    ] {
        let mut other = s.clone();
        *other.pointer_mut(pointer).unwrap() = value;
        assert!(!allowed(&other, &r), "{pointer}");
    }
}
