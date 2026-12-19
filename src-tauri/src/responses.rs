//! Adapt Responses to the same validated message/usage contract as Chat Completions.
//! Only a completed response is actionable. Streaming deltas never execute tools.
use crate::agent_model::{ModelRequest, normalize_response};
use crate::protocol::{NativeError, NativeResult};
use serde_json::{Value, json};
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
fn normalize(r: &ModelRequest, p: &Value, plan: bool) -> NativeResult<Value> {
    if p["status"] != "completed" || !p["error"].is_null() || !p["incomplete_details"].is_null() {
        return Err(invalid());
    }
    let mut text = String::new();
    let mut calls = vec![];
    for item in p["output"].as_array().ok_or_else(invalid)? {
        if item
            .get("status")
            .is_some_and(|s| !s.is_null() && s != "completed")
        {
            return Err(invalid());
        }
        match item["type"].as_str() {
            Some("reasoning") => continue,
            Some("message") if item["role"] == "assistant" => {
                for part in item["content"].as_array().ok_or_else(invalid)? {
                    if part["type"] != "output_text" {
                        return Err(invalid());
                    }
                    text.push_str(part["text"].as_str().ok_or_else(invalid)?);
                }
            }
            Some("function_call") => {
                if !item["namespace"].is_null() && (!plan || item["namespace"] != NS) {
                    return Err(invalid());
                }
                calls.push(json!({"id":item["call_id"],"type":"function","function":{"name":item["name"],"arguments":item["arguments"]}}));
            }
            _ => return Err(invalid()),
        }
    }
    let mut message =
        json!({"role":"assistant","content":if text.is_empty(){None}else{Some(text)}});
    let finish = if calls.is_empty() {
        "stop"
    } else {
        message["tool_calls"] = json!(calls);
        "tool_calls"
    };
    let mut usage = json!({});
    if !p["usage"].is_null() {
        if !p["usage"].is_object() {
            return Err(invalid());
        }
        for (from, to) in [
            ("input_tokens", "prompt_tokens"),
            ("output_tokens", "completion_tokens"),
            ("total_tokens", "total_tokens"),
        ] {
            if let Some(value) = p["usage"].get(from) {
                usage[to] = value.clone();
            }
        }
    }
    normalize_response(
        r,
        &json!({"choices":[{"finish_reason":finish,"message":message}],"usage":usage}),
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
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| NativeError::new("network", "模型返回中断。"))?
    {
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
