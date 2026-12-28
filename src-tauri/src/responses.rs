//! Only a completed response is actionable. Streaming deltas never execute tools.
use crate::agent_model::{
    Message, ModelRequest, TOOL_ARGUMENT_BYTES, ToolCall, id, valid_tool_arguments, validate_usage,
};
use crate::protocol::{NativeError, NativeResult};
use serde_json::{Value, json};
use std::collections::HashSet;
const NS: &str = "vesivo";
fn invalid() -> NativeError {
    NativeError::new("protocol", "Responses 返回不完整，未执行本轮计划。")
}

pub(crate) fn wire(r: &ModelRequest, model: &str, plan: bool) -> Value {
    let mut input = vec![];
    for m in &r.messages {
        if m.role == "tool" {
            input.push(
                json!({"type":"function_call_output","call_id":m.tool_call_id,"output":m.content}),
            );
            continue;
        }
        if let Some(content) = &m.content {
            let role = if plan && m.role == "system" {
                "developer"
            } else {
                m.role.as_str()
            };
            if role == "user" && !r.images.is_empty() {
                let first = if r.is_image_observation() {
                    serde_json::from_str::<Value>(content)
                        .ok()
                        .and_then(|data| data["imageStart"].as_u64())
                        .unwrap_or(1)
                } else {
                    1
                };
                let mut parts = vec![json!({"type":"input_text","text":content})];
                for (index, image) in r.images.iter().enumerate() {
                    parts.push(json!({"type":"input_text","text":format!("图片 {} · 消息 {}",first.saturating_add(index as u64),image.message_id)}));
                    parts.push(json!({"type":"input_image","image_url":format!("data:image/jpeg;base64,{}",image.jpeg),"detail":"auto"}));
                }
                input.push(json!({"role":role,"content":parts}));
            } else {
                input.push(json!({"role":role,"content":content}));
            }
        }
        for c in &m.tool_calls {
            let mut item = json!({"type":"function_call","name":c.name,"arguments":c.arguments.to_string(),"call_id":c.id});
            if plan {
                item["namespace"] = json!(NS);
            }
            input.push(item);
        }
    }
    // Let both services set the output budget, which can include reasoning tokens.
    let mut body = json!({"model":model,"input":input,"stream":true,"store":false});
    if !r.tools.is_empty() {
        let functions:Vec<_>=r.tools.iter().map(|t|json!({"type":"function","name":t.name,"parameters":t.parameters,"description":t.description,"strict":false})).collect();
        body["tools"] = if plan {
            json!([{"type":"namespace","name":NS,"description":"Vesivo tools for the current conversation.","tools":functions}])
        } else {
            json!(functions)
        };
        body["parallel_tool_calls"] = json!(false);
        body["tool_choice"] = json!("auto");
    }
    body
}
pub(crate) fn normalize(r: &ModelRequest, p: &Value, plan: bool) -> NativeResult<Value> {
    if p["status"] != "completed" || !p["error"].is_null() || !p["incomplete_details"].is_null() {
        return Err(invalid());
    }
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut ids = HashSet::new();
    for item in p["output"].as_array().ok_or_else(invalid)? {
        if item
            .get("status")
            .is_some_and(|s| !s.is_null() && s != "completed")
        {
            return Err(invalid());
        }
        match item["type"].as_str() {
            Some("reasoning") => continue,
            Some("message") => {
                if item["role"] != "assistant" {
                    return Err(NativeError::new(
                        "unsupported",
                        "模型响应角色不符合当前协议。",
                    ));
                }
                for part in item["content"].as_array().ok_or_else(invalid)? {
                    if part["type"] == "refusal" {
                        return Err(NativeError::new(
                            "unsupported",
                            "模型响应包含拒绝标记，计划未执行。",
                        ));
                    }
                    if part["type"] != "output_text" {
                        return Err(invalid());
                    }
                    text.push_str(part["text"].as_str().ok_or_else(invalid)?);
                    if text.len() > 16384 {
                        return Err(invalid());
                    }
                }
            }
            Some("function_call") => {
                let name = item["name"].as_str().ok_or_else(invalid)?;
                let call_id = item["call_id"].as_str().ok_or_else(invalid)?;
                if calls.len() >= 8
                    || (!item["namespace"].is_null() && (!plan || item["namespace"] != NS))
                    || !r.tools.iter().any(|tool| tool.name == name)
                    || !id(call_id)
                    || !ids.insert(call_id)
                {
                    return Err(invalid());
                }
                // A supplementary character may arrive as two \uXXXX escapes.
                // Allow up to 48,000 bytes of escaped text plus escaped fields.
                let wire_limit = if name == "messages_reply" {
                    64 * 1024
                } else {
                    TOOL_ARGUMENT_BYTES
                };
                let raw = item["arguments"]
                    .as_str()
                    .filter(|s| s.len() <= wire_limit)
                    .ok_or_else(invalid)?;
                let arguments: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
                if !valid_tool_arguments(name, &arguments) {
                    return Err(invalid());
                }
                calls.push(ToolCall {
                    id: call_id.to_owned(),
                    name: name.to_owned(),
                    arguments,
                });
            }
            _ => return Err(invalid()),
        }
    }
    if calls.is_empty() && text.trim().is_empty() {
        return Err(invalid());
    }
    let mut usage = json!({});
    if !p["usage"].is_null() {
        let counts = p["usage"].as_object().ok_or_else(invalid)?;
        for (from, to) in [
            ("input_tokens", "promptTokens"),
            ("output_tokens", "completionTokens"),
            ("total_tokens", "totalTokens"),
        ] {
            if let Some(value) = counts.get(from) {
                usage[to] = json!(
                    value
                        .as_u64()
                        .filter(|n| *n <= 1_000_000_000)
                        .ok_or_else(invalid)?
                );
            }
        }
    }
    validate_usage(&usage)?;
    let message = Message {
        role: "assistant".into(),
        content: (!text.is_empty()).then_some(text),
        tool_calls: calls,
        tool_call_id: None,
    };
    Ok(
        json!({"callId":r.call_id,"ok":true,"modelFingerprint":r.model_fingerprint,"message":message,"usage":usage}),
    )
}

fn event(data: &str) -> NativeResult<Option<Value>> {
    if data.is_empty() {
        return Ok(None);
    }
    if data == "[DONE]" {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(data).map_err(|_| invalid())?;
    match value["type"].as_str() {
        Some("response.completed") => Ok(Some(value["response"].clone())),
        Some("response.failed" | "response.incomplete" | "response.cancelled" | "error") | None => {
            Err(invalid())
        }
        _ => Ok(None),
    }
}
pub(crate) async fn read(
    r: &ModelRequest,
    mut response: reqwest::Response,
    plan: bool,
    deadline_observed: &std::sync::atomic::AtomicBool,
) -> NativeResult<Value> {
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|x| x.to_str().ok())
        .and_then(|x| x.split(';').next())
        .unwrap_or("")
        .trim();
    let stream = kind.eq_ignore_ascii_case("text/event-stream");
    if !stream && (plan || !kind.eq_ignore_ascii_case("application/json")) {
        return Err(invalid());
    }
    let mut total = 0;
    let mut buffer = Vec::new();
    let mut data = String::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            deadline_observed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        NativeError::new("network", "模型返回中断。")
    })? {
        total += chunk.len();
        if total > 2 * 1024 * 1024 {
            return Err(invalid());
        }
        buffer.extend_from_slice(&chunk);
        if !stream {
            continue;
        }
        let mut start = 0;
        for (i, b) in buffer.iter().enumerate() {
            if *b != b'\n' {
                continue;
            }
            let line = std::str::from_utf8(&buffer[start..i])
                .map_err(|_| invalid())?
                .trim_end_matches('\r');
            start = i + 1;
            if line.is_empty() {
                if let Some(p) = event(&data)? {
                    return normalize(r, &p, plan);
                }
                data.clear();
            } else if let Some(part) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(part.trim_start());
            }
        }
        buffer.drain(..start);
        if data.len() + buffer.len() > 524288 {
            return Err(invalid());
        }
    }
    if stream {
        return Err(invalid());
    }
    normalize(
        r,
        &serde_json::from_slice(&buffer).map_err(|_| invalid())?,
        plan,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_model::{Message, Tool, ToolCall};
    fn request() -> ModelRequest {
        let tool = Tool {
            name: "memory_search".into(),
            description: "search".into(),
            parameters: json!({"type":"object","properties":{}}),
        };
        let msg = |role: &str, content: &str| Message {
            role: role.into(),
            content: Some(content.into()),
            tool_calls: vec![],
            tool_call_id: None,
        };
        let mut call = msg("assistant", "");
        call.content = None;
        call.tool_calls.push(ToolCall {
            id: "call_1".into(),
            name: "memory_search".into(),
            arguments: json!({}),
        });
        let mut result = msg("tool", "result");
        result.tool_call_id = Some("call_1".into());
        ModelRequest {
            images: vec![],
            call_id: "test".into(),
            task_id: "task".into(),
            policy_id: "policy".into(),
            policy_version: 1,
            chat_id: "oc_test".into(),
            account_key: "a".repeat(64),
            model_fingerprint: "b".repeat(64),
            messages: vec![
                msg("system", "rules"),
                msg("user", "question"),
                call,
                result,
            ],
            tools: vec![tool],
            timeout_ms: 5000,
        }
    }
    #[test]
    fn vision_sends_only_inline_jpegs_bound_to_the_user_turn_for_api_and_chatgpt() {
        use crate::agent_model::ModelImage;
        use base64::{Engine, engine::general_purpose::STANDARD};
        let mut r = request();
        let mut data = vec![0xff, 0xd8, 0xff];
        data.extend([1; 120_000]);
        data.extend([0xff, 0xd9]);
        let valid = STANDARD.encode(&data);
        for id in ["om_one", "om_two"] {
            r.images.push(ModelImage {
                message_id: id.into(),
                jpeg: valid.clone(),
            });
        }
        r.validate().unwrap();
        for plan in [false, true] {
            let out = wire(&r, "model", plan);
            assert_eq!(out["input"][0]["content"], "rules");
            let parts = &out["input"][1]["content"];
            assert_eq!(parts[0], json!({"type":"input_text","text":"question"}));
            assert_eq!(parts[1]["text"], "图片 1 · 消息 om_one");
            assert_eq!(parts[3]["text"], "图片 2 · 消息 om_two");
            for i in [2, 4] {
                assert_eq!(parts[i]["type"], "input_image");
                assert_eq!(
                    parts[i]["image_url"],
                    format!("data:image/jpeg;base64,{valid}")
                );
            }
            assert_eq!(out["input"][3]["output"], "result");
            assert_eq!(out["store"], false);
        }
        for bad in [
            "https://example.invalid/image",
            "file:///invalid",
            "data:image/jpeg;base64,xxx",
            "/9j/%%%",
        ] {
            r.images[0].jpeg = bad.into();
            assert!(r.validate().is_err());
        }
        r.images[0].jpeg = valid;
        r.messages.push(r.messages[1].clone());
        assert!(r.validate().is_err());
        r.messages.pop();
        r.images.resize(5, r.images[0].clone());
        r.validate().unwrap();
        data.resize(vesivo_core::vision::MAX_JPEG - 2, 1);
        data.extend([0xff, 0xd9]);
        for image in &mut r.images {
            image.jpeg = STANDARD.encode(&data);
        }
        assert!(r.validate().is_err());
        r.images.pop();
        r.validate().unwrap();
    }
    #[test]
    fn full_length_reply_arguments_survive_escaped_json_and_history_for_both_connections() {
        for plan in [false, true] {
            for (ch, encoded) in [("汉", "汉"), ("汉", r"\u6c49"), ("𠀀", r"\ud840\udc00")] {
                let mut r = request();
                r.tools[0].name = "messages_reply".into();
                let args = json!({"chatId":"oc_test","parentMessageId":"om_1","sourceDocumentIds":[],"text":ch.repeat(4000)});
                let raw = args.to_string().replace(ch, encoded);
                let p = json!({"status":"completed","output":[{"type":"function_call","name":"messages_reply","call_id":"call_1","arguments":raw}]});
                let normalized = normalize(&r, &p, plan).unwrap();
                assert_eq!(normalized["message"]["toolCalls"][0]["arguments"], args);
                r.messages[2] = serde_json::from_value(normalized["message"].clone()).unwrap();
                r.validate().unwrap();
                let next = wire(&r, "test", plan);
                assert_eq!(next["input"][2]["arguments"], args.to_string());
            }
        }
    }
    #[test]
    fn reply_allowance_does_not_accept_malformed_arguments_or_enlarge_other_tools() {
        let mut r = request();
        let mut p = json!({"status":"completed","output":[{"type":"function_call","name":"memory_search","call_id":"call_1","arguments":json!({"query":"汉".repeat(2800)}).to_string()}]});
        assert!(normalize(&r, &p, false).is_err());
        r.messages[2].tool_calls[0].arguments = json!({"query":"汉".repeat(2800)});
        assert!(r.validate().is_err());
        r.tools[0].name = "messages_reply".into();
        p["output"][0]["name"] = json!("messages_reply");
        for bad in [
            json!({"text":"正文"}),
            json!(r#"{"text":"未闭合""#),
            json!("[]"),
            json!("null"),
            json!(json!({"text":"汉".repeat(9000)}).to_string()),
            json!(json!({"text":"正常","parentMessageId":"x".repeat(8193)}).to_string()),
        ] {
            p["output"][0]["arguments"] = bad;
            assert!(normalize(&r, &p, false).is_err());
        }
    }
    #[test]
    fn only_reply_review_can_compare_two_complete_long_drafts() {
        let mut r = request();
        r.messages.truncate(2);
        r.messages[1].content = Some(
            json!({"draft":"𠀀".repeat(4000),"actual":"𠀁".repeat(4000),"incoming":["你好"]})
                .to_string(),
        );
        assert!(r.validate().is_err());
        r.messages[0].content = Some(vesivo_core::REPLY_REVIEW_PROMPT.into());
        r.validate().unwrap();
        r.tools[0].name = "messages_reply".into();
        assert!(r.validate().is_err());
        r.tools[0].name = "memory_search".into();
        r.messages[1].content = Some("x".repeat(vesivo_core::REPLY_REVIEW_BYTES));
        assert!(r.validate().is_err());
    }
    #[test]
    fn plan_and_api_round_trip_tools_usage_and_history_without_service_state() {
        let r = request();
        r.validate().unwrap();
        let plan = wire(&r, "test", true);
        assert_eq!(plan["input"][0]["role"], "developer");
        assert_eq!(plan["input"][2]["namespace"], NS);
        assert_eq!(plan["input"][3]["call_id"], "call_1");
        assert_eq!(plan["input"][3]["output"], "result");
        assert_eq!(plan["tools"][0]["type"], "namespace");
        assert_eq!(plan["stream"], true);
        assert_eq!(plan["store"], false);
        assert!(plan.get("max_output_tokens").is_none());
        let api = wire(&r, "test", false);
        assert!(api.get("max_output_tokens").is_none());
        assert_eq!(api["tools"][0]["type"], "function");
        let mut p = json!({"status":"completed","output":[{"type":"function_call","name":"memory_search","namespace":"vesivo","arguments":"{}","call_id":"call_2"}],"usage":{"input_tokens":12,"output_tokens":4,"total_tokens":16}});
        let normalized = normalize(&r, &p, true).unwrap();
        assert_eq!(
            normalized["usage"],
            json!({"promptTokens":12,"completionTokens":4,"totalTokens":16})
        );
        assert_eq!(normalized["message"]["toolCalls"][0]["id"], "call_2");
        assert!(normalize(&r, &p, false).is_err());
        p["output"][0]["namespace"] = Value::Null;
        assert!(normalize(&r, &p, false).is_ok());
        p["status"] = json!("incomplete");
        assert!(normalize(&r, &p, false).is_err());
        p["status"] = json!("completed");
        p["output"][0]["name"] = json!("shell");
        assert!(normalize(&r, &p, false).is_err());
        assert!(
            event(r#"{"type":"response.output_item.done","item":{"type":"function_call"}}"#)
                .unwrap()
                .is_none()
        );
        assert!(event("[DONE]").is_err());
        assert!(event(r#"{"type":"response.failed"}"#).is_err());
    }

    #[tokio::test]
    async fn streamed_reasoning_counts_toward_usage_and_only_completed_tools_are_released() {
        let r = request();
        let call = json!({"type":"function_call","name":"memory_search","call_id":"call_2","arguments":"{}"});
        let stream = |status: &str, details: Value| {
            let item = json!({"type":"response.output_item.done","item":call});
            let terminal = json!({"type":format!("response.{status}"),"response":{
                "status":status,"incomplete_details":details,
                "output":[{"type":"reasoning","content":[{"type":"reasoning_text","text":"private fixture"}]},call],
                "usage":{"input_tokens":100,"output_tokens":4096,"total_tokens":4196,
                         "output_tokens_details":{"reasoning_tokens":4050}}
            }});
            tauri::http::Response::builder()
                .header("content-type", "text/event-stream")
                .body(format!("data: {item}\n\ndata: {terminal}\n\n"))
                .unwrap()
                .into()
        };
        let deadline = std::sync::atomic::AtomicBool::new(false);
        let value = read(&r, stream("completed", Value::Null), false, &deadline)
            .await
            .unwrap();
        assert_eq!(value["usage"]["completionTokens"], 4096);
        assert_eq!(value["usage"]["totalTokens"], 4196);
        assert_eq!(value["message"]["toolCalls"][0]["id"], "call_2");
        assert!(!value.to_string().contains("private fixture"));

        let truncated = stream("incomplete", json!({"reason":"max_output_tokens"}));
        assert_eq!(
            read(&r, truncated, false, &deadline)
                .await
                .unwrap_err()
                .kind,
            "protocol"
        );
    }
}
