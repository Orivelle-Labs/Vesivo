//! Only a completed response is actionable. Streaming deltas never execute tools.
use crate::agent_model::{Message, ModelRequest, ToolCall, id, object, validate_usage};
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
            input.push(json!({"role":role,"content":content}));
        }
        for c in &m.tool_calls {
            let mut item = json!({"type":"function_call","name":c.name,"arguments":c.arguments.to_string(),"call_id":c.id});
            if plan {
                item["namespace"] = json!(NS);
            }
            input.push(item);
        }
    }
    let mut body = json!({"model":model,"input":input,"stream":true,"store":false});
    if !plan {
        body["max_output_tokens"] = json!(r.max_output_tokens);
    }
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
                let raw = item["arguments"]
                    .as_str()
                    .filter(|s| s.len() <= 8192)
                    .ok_or_else(invalid)?;
                let arguments: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
                if !object(&arguments, 8192) {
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
            max_output_tokens: 500,
            timeout_ms: 5000,
        }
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
        assert_eq!(api["max_output_tokens"], 500);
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
}
