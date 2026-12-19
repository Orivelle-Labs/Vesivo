//! Private, bounded worker-to-native inference. No saved secret crosses this boundary.
use crate::{
    model::{ModelStore, validate_endpoint},
    protocol::{NativeError, NativeResult},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

pub const TOOL_NAMES: &[&str] = &[
    "documents_search",
    "documents_read",
    "messages_reply",
    "tasks_create",
    "tasks_update",
    "tasks_wait",
    "memory_search",
    "memory_remember",
    "calendar_free_busy",
    "calendar_create",
];
const MAX_RESPONSE: usize = 262144;
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Message {
    pub role: String,
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRequest {
    pub call_id: String,
    pub task_id: String,
    pub account_key: String,
    pub chat_id: String,
    pub policy_id: String,
    pub policy_version: u64,
    pub model_fingerprint: String,
    pub messages: Vec<Message>,
    pub tools: Vec<Tool>,
    pub max_output_tokens: u32,
    pub timeout_ms: u64,
}

fn invalid() -> NativeError {
    NativeError::new("protocol", "模型工具协议不完整或超出允许范围，任务已停止。")
}
fn cancelled() -> NativeError {
    NativeError::new("process", "模型推理已停止，已用请求额度保留。")
}
fn id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 160
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn object(v: &Value, max: usize) -> bool {
    v.is_object() && v.to_string().len() <= max
}
impl ModelRequest {
    pub fn validate(&self) -> NativeResult<()> {
        if ![&self.call_id, &self.task_id, &self.policy_id]
            .iter()
            .all(|v| id(v))
            || !self.chat_id.starts_with("oc_")
            || !id(&self.chat_id)
            || self.account_key.len() != 64
            || !self.account_key.bytes().all(|b| b.is_ascii_hexdigit())
            || self.model_fingerprint.len() != 64
            || !self
                .model_fingerprint
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || self.policy_version == 0
            || !(1..=2048).contains(&self.max_output_tokens)
            || !(1000..=60000).contains(&self.timeout_ms)
            || self.messages.is_empty()
            || self.messages.len() > 64
            || self.tools.is_empty()
            || self.tools.len() > TOOL_NAMES.len()
        {
            return Err(invalid());
        }
        let mut tools = HashSet::new();
        for t in &self.tools {
            if !TOOL_NAMES.contains(&t.name.as_str())
                || !tools.insert(t.name.clone())
                || t.description.len() > 2048
                || !object(&t.parameters, 16384)
                || t.parameters["type"] != "object"
            {
                return Err(invalid());
            }
        }
        let mut chars = 0;
        let mut pending = HashSet::new();
        let mut call_ids = HashSet::new();
        for m in &self.messages {
            chars += m.content.as_ref().map_or(0, String::len);
            if !["system", "user", "assistant", "tool"].contains(&m.role.as_str())
                || m.tool_calls.len() > 8
                || m.content.as_ref().is_some_and(|s| s.len() > 24000)
                || (m.role != "assistant" && !m.tool_calls.is_empty())
                || (m.role != "tool" && m.tool_call_id.is_some())
                || (m.role != "assistant" && m.content.is_none())
            {
                return Err(invalid());
            }
            if m.role == "tool" {
                if !m.tool_call_id.as_ref().is_some_and(|c| pending.remove(c)) {
                    return Err(invalid());
                }
            } else {
                if !pending.is_empty() {
                    return Err(invalid());
                }
                for c in &m.tool_calls {
                    if !id(&c.id)
                        || !call_ids.insert(c.id.clone())
                        || !tools.contains(&c.name)
                        || !object(&c.arguments, 8192)
                    {
                        return Err(invalid());
                    }
                    chars += c.arguments.to_string().len();
                    pending.insert(c.id.clone());
                }
            }
        }
        if !pending.is_empty()
            || chars > 24000
            || serde_json::to_vec(self).map_err(|_| invalid())?.len() > 131072
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn wire(&self, model: &str) -> Value {
        let messages:Vec<Value>=self.messages.iter().map(|m|{let mut v=json!({"role":m.role,"content":m.content});if !m.tool_calls.is_empty(){v["tool_calls"]=json!(m.tool_calls.iter().map(|c|json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":c.arguments.to_string()}})).collect::<Vec<_>>())}if let Some(id)=&m.tool_call_id{v["tool_call_id"]=json!(id)}v}).collect();
        json!({"model":model,"messages":messages,"tools":self.tools.iter().map(|t|json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.parameters}})).collect::<Vec<_>>(),"tool_choice":"auto","parallel_tool_calls":false,"max_tokens":self.max_output_tokens,"stream":false})
    }
}
#[derive(Default)]
pub struct ModelCalls {
    active: Mutex<HashMap<String, Arc<Cancel>>>,
    cancelled: Mutex<VecDeque<String>>,
    generation: AtomicU64,
}
#[derive(Default)]
struct Cancel {
    cancelled: AtomicBool,
    notify: Notify,
}
struct ActiveCall<'a> {
    calls: &'a ModelCalls,
    id: String,
    cancel: Arc<Cancel>,
}
impl Drop for ActiveCall<'_> {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}
impl Cancel {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_one();
    }
}
impl ModelStore {
    pub fn cancel_call(&self, id: &str) {
        if !self::id(id) {
            return;
        }
        let mut cancelled = self
            .calls
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !cancelled.iter().any(|s| s == id) {
            if cancelled.len() >= 1024 {
                cancelled.pop_front();
            }
            cancelled.push_back(id.to_owned());
        }
        if let Some(c) = self
            .calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            c.cancel()
        }
    }
    pub fn cancel_all(&self) {
        self.codex.cancel();
        self.calls.generation.fetch_add(1, Ordering::SeqCst);
        for c in self
            .calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
        {
            c.cancel()
        }
    }
    pub fn inference_generation(&self) -> u64 {
        self.calls.generation.load(Ordering::SeqCst)
    }
    pub async fn infer(&self, r: ModelRequest, current: impl Fn() -> bool) -> NativeResult<Value> {
        r.validate()?;
        if !current()
            || self
                .calls
                .cancelled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|s| s == &r.call_id)
        {
            return Err(cancelled());
        }
        let cancel = Arc::new(Cancel::default());
        {
            let mut calls = self.calls.active.lock().unwrap_or_else(|e| e.into_inner());
            if calls.len() >= 2 || calls.contains_key(&r.call_id) {
                return Err(NativeError::new(
                    "conflict",
                    "已有模型请求正在执行，请等待当前结果。",
                ));
            }
            calls.insert(r.call_id.clone(), cancel.clone());
        }
        let _registration = ActiveCall {
            calls: &self.calls,
            id: r.call_id.clone(),
            cancel: cancel.clone(),
        };
        // A cancellation can arrive while this call is waiting to register.
        if self
            .calls
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|s| s == &r.call_id)
        {
            cancel.cancel();
        }
        let result = if self.active_protocol()? == "codex-app-server" {
            self.infer_codex(&r, &current, &cancel.cancelled).await
        } else {
            tokio::select! {biased;_ = cancel.notify.notified()=>Err(cancelled()),v = tokio::time::timeout(Duration::from_millis(r.timeout_ms),self.infer_inner(&r,&current,&cancel))=>v.unwrap_or_else(|_|Err(NativeError::new("network","模型请求超时，任务已保留，未自动重试。")))}
        };
        self.calls
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&r.call_id);
        if cancel.cancelled.load(Ordering::SeqCst)
            || !current()
            || self.fingerprint()?.as_deref() != Some(r.model_fingerprint.as_str())
        {
            return Err(cancelled());
        }
        result
    }
    pub(crate) async fn infer_codex(
        &self,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancelled: &AtomicBool,
    ) -> NativeResult<Value> {
        self.codex.ensure_healthy()?;
        if self.internal_metadata()?["ready"] != true
            || self.fingerprint()?.as_deref() != Some(r.model_fingerprint.as_str())
        {
            return Err(NativeError::new(
                "auth",
                "本机 Codex 尚未完成本次启动的核对，请先在设置中重新核对并保存。",
            ));
        }
        let saved = self.saved_codex()?.ok_or_else(invalid)?;
        let runtime = self.codex.clone();
        let stop = runtime.job();
        struct StopOnDrop(Arc<AtomicBool>);
        impl Drop for StopOnDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let guard = StopOnDrop(stop.clone());
        let owned = r.clone();
        let process_stop = stop.clone();
        let mut handle =
            tokio::task::spawn_blocking(move || runtime.run(&saved, &owned, process_stop));
        let mut aborted = false;
        let result = loop {
            tokio::select! {
                result=&mut handle=>break result.unwrap_or_else(|_|Err(NativeError::new("process","本机 Codex 操作中断，计划未执行。"))),
                _=tokio::time::sleep(Duration::from_millis(20))=>{
                    if cancelled.load(Ordering::SeqCst) || !current() || self.fingerprint()?.as_deref()!=Some(r.model_fingerprint.as_str()) {aborted=true;stop.store(true,Ordering::SeqCst);}
                }
            }
        };
        drop(guard);
        if result
            .as_ref()
            .is_err_and(|e| ["conflict", "auth", "unsupported"].contains(&e.kind))
        {
            self.invalidate_codex_configuration()?;
        }
        if aborted {
            return Err(self::cancelled());
        }
        // This is the native result-acceptance point after the blocking job.
        // Runtime.run may have returned before a different job was quarantined.
        self.codex.accept(|| result)
    }
    async fn infer_inner(
        &self,
        r: &ModelRequest,
        current: &impl Fn() -> bool,
        cancel: &Cancel,
    ) -> NativeResult<Value> {
        let (saved, key) = self.inference_secret(&r.model_fingerprint)?;
        if cancel.cancelled.load(Ordering::SeqCst) || !current() {
            return Err(cancelled());
        }
        let key = std::str::from_utf8(&key)
            .map_err(|_| NativeError::new("auth", "模型密钥不可用，请重新保存。"))?;
        let mut url = validate_endpoint(&saved.endpoint)?;
        let path = url.path().trim_end_matches('/');
        let path = if path.ends_with("/chat/completions") {
            path.to_owned()
        } else {
            format!("{path}/chat/completions")
        };
        url.set_path(&path);
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_millis(r.timeout_ms))
            .build()
            .map_err(|_| NativeError::new("network", "无法准备模型连接。"))?;
        if cancel.cancelled.load(Ordering::SeqCst)
            || !current()
            || self.fingerprint()?.as_deref() != Some(r.model_fingerprint.as_str())
        {
            return Err(cancelled());
        }
        let mut response = client
            .post(url)
            .bearer_auth(key)
            .json(&r.wire(&saved.model))
            .send()
            .await
            .map_err(|_| NativeError::new("network", "模型连接中断，任务已保留。"))?;
        let status = response.status();
        if [401, 403].contains(&status.as_u16()) {
            return Err(NativeError::new("auth", "模型服务未接受当前凭据或权限。"));
        }
        if status.as_u16() == 429 {
            return Err(NativeError::new(
                "rate_limit",
                "模型服务限制了请求，未自动重试。",
            ));
        }
        if !status.is_success() {
            return Err(NativeError::new(
                if status.is_server_error() {
                    "network"
                } else {
                    "unsupported"
                },
                "模型服务未完成当前工具调用请求，请核对接口能力。",
            ));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
            || !response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| {
                    s.split(';')
                        .next()
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
                })
        {
            return Err(invalid());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| NativeError::new("network", "读取模型结果时连接中断。"))?
        {
            if body.len() + chunk.len() > MAX_RESPONSE {
                return Err(invalid());
            }
            body.extend_from_slice(&chunk)
        }
        let payload: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        normalize_response(r, &payload)
    }
}
pub fn normalize_response(r: &ModelRequest, payload: &Value) -> NativeResult<Value> {
    let choices = payload["choices"].as_array().ok_or_else(invalid)?;
    if choices.len() != 1 {
        return Err(invalid());
    }
    let choice = &choices[0];
    let m = &choice["message"];
    if m["role"] != "assistant" || m["refusal"].is_string() {
        return Err(NativeError::new(
            "unsupported",
            "模型未能完成此项推理，任务等待本人处理。",
        ));
    }
    let content = match m.get("content") {
        Some(Value::String(s)) if s.len() <= 16384 => Some(s.clone()),
        Some(Value::Null) => None,
        _ => return Err(invalid()),
    };
    let calls = match m.get("tool_calls") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(c)) if !c.is_empty() && c.len() <= 8 => c.clone(),
        _ => return Err(invalid()),
    };
    let allowed: HashSet<_> = r.tools.iter().map(|t| t.name.as_str()).collect();
    let mut ids = HashSet::new();
    let mut normalized = Vec::new();
    for c in calls {
        let name = c["function"]["name"].as_str().ok_or_else(invalid)?;
        let call_id = c["id"].as_str().ok_or_else(invalid)?;
        let args = c["function"]["arguments"]
            .as_str()
            .filter(|a| a.len() <= 8192)
            .ok_or_else(invalid)?;
        let args: Value = serde_json::from_str(args).map_err(|_| invalid())?;
        if c["type"] != "function"
            || !allowed.contains(name)
            || !id(call_id)
            || !ids.insert(call_id.to_owned())
            || !object(&args, 8192)
        {
            return Err(invalid());
        }
        normalized.push(ToolCall {
            id: call_id.to_owned(),
            name: name.to_owned(),
            arguments: args,
        });
    }
    if normalized.is_empty() {
        if choice["finish_reason"] != "stop" || content.as_ref().is_none_or(|s| s.trim().is_empty())
        {
            return Err(invalid());
        }
    } else if choice["finish_reason"] != "tool_calls" {
        return Err(invalid());
    }
    let mut usage = json!({});
    if let Some(u) = payload.get("usage").filter(|v| !v.is_null()) {
        if !u.is_object() {
            return Err(invalid());
        }
        for (wire, name) in [
            ("prompt_tokens", "promptTokens"),
            ("completion_tokens", "completionTokens"),
            ("total_tokens", "totalTokens"),
        ] {
            if let Some(v) = u.get(wire) {
                let n = v
                    .as_u64()
                    .filter(|n| *n <= 1_000_000_000)
                    .ok_or_else(invalid)?;
                usage[name] = json!(n)
            }
        }
    }
    validate_usage(&usage)?;
    Ok(
        json!({"callId":r.call_id,"ok":true,"modelFingerprint":r.model_fingerprint,"message":Message{role:"assistant".into(),content,tool_calls:normalized,tool_call_id:None},"usage":usage}),
    )
}
pub(crate) fn validate_usage(usage: &Value) -> NativeResult<()> {
    if let Some(total) = usage["totalTokens"].as_u64() {
        let prompt = usage["promptTokens"].as_u64();
        let completion = usage["completionTokens"].as_u64();
        if prompt.is_some_and(|n| n > total)
            || completion.is_some_and(|n| n > total)
            || prompt
                .zip(completion)
                .is_some_and(|(p, c)| p.saturating_add(c) > total)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contradictory_usage_never_releases_a_plan_and_conservative_totals_are_valid() {
        let (dir, store) = store("https://fixture.example/v1");
        let request = request(&store);
        let mut response: Value = serde_json::from_str(TOOL).unwrap();
        for usage in [
            json!({"prompt_tokens":10000,"completion_tokens":5000,"total_tokens":0}),
            json!({"prompt_tokens":10,"total_tokens":9}),
            json!({"completion_tokens":10,"total_tokens":9}),
        ] {
            response["usage"] = usage;
            assert_eq!(
                normalize_response(&request, &response).unwrap_err().kind,
                "protocol"
            );
        }
        response["usage"] = json!({"prompt_tokens":10,"completion_tokens":4,"total_tokens":20});
        assert!(normalize_response(&request, &response).is_ok());
        response["usage"] = json!({});
        assert!(normalize_response(&request, &response).is_ok());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    use crate::{model::Vault, protocol::ModelSave};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        path::PathBuf,
        sync::mpsc,
    };
    #[derive(Default)]
    struct MemoryVault(Mutex<HashMap<String, Vec<u8>>>);
    impl Vault for MemoryVault {
        fn set(&self, a: &str, k: &[u8]) -> NativeResult<()> {
            self.0.lock().unwrap().insert(a.into(), k.to_vec());
            Ok(())
        }
        fn get(&self, a: &str) -> NativeResult<Vec<u8>> {
            self.0.lock().unwrap().get(a).cloned().ok_or_else(invalid)
        }
        fn delete(&self, a: &str) -> NativeResult<()> {
            self.0.lock().unwrap().remove(a);
            Ok(())
        }
    }
    fn store(endpoint: &str) -> (PathBuf, Arc<ModelStore>) {
        let dir = std::env::current_dir()
            .unwrap()
            .join("../.local/native-agent-unit")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let s = Arc::new(
            ModelStore::open_with_vault(
                &dir.join("native.sqlite"),
                Arc::new(MemoryVault::default()),
            )
            .unwrap(),
        );
        s.save(ModelSave {
            protocol: "openai-chat-completions".into(),
            endpoint: endpoint.into(),
            model: "fixture-model".into(),
            api_key: Some("fixture-private-key".into()),
        })
        .unwrap();
        (dir, s)
    }
    fn request(s: &ModelStore) -> ModelRequest {
        ModelRequest {
            call_id: uuid::Uuid::new_v4().to_string(),
            task_id: "task-1".into(),
            account_key: "a".repeat(64),
            chat_id: "oc_fixture".into(),
            policy_id: "policy-1".into(),
            policy_version: 1,
            model_fingerprint: s.fingerprint().unwrap().unwrap(),
            messages: vec![Message {
                role: "user".into(),
                content: Some("Find the owner-selected document.".into()),
                tool_calls: vec![],
                tool_call_id: None,
            }],
            tools: vec![Tool {
                name: "documents_search".into(),
                description: "Search selected documents".into(),
                parameters: json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"],"additionalProperties":false}),
            }],
            max_output_tokens: 128,
            timeout_ms: 5000,
        }
    }
    fn server(
        responses: Vec<(String, String)>,
        delay: Duration,
    ) -> (String, mpsc::Receiver<String>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut c, _) = listener.accept().unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut data = vec![];
                let mut chunk = [0; 8192];
                loop {
                    let n = c.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
                        let h = String::from_utf8_lossy(&data[..i]);
                        let len = h
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|s| s.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                tx.send(String::from_utf8(data).unwrap()).unwrap();
                std::thread::sleep(delay);
                let extra = if status.starts_with("302") {
                    "Location: http://127.0.0.1:1/not-followed\r\n"
                } else {
                    ""
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (endpoint, rx, thread)
    }
    const TOOL: &str = r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_fixture","type":"function","function":{"name":"documents_search","arguments":"{\"query\":\"release\"}"}}]}}],"usage":{"prompt_tokens":10,"completion_tokens":4,"total_tokens":14}}"#;
    const TEXT: &str = r#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"The selected document was found."}}],"usage":{"total_tokens":9}}"#;
    #[test]
    fn rejects_arbitrary_tools_payload_overrides_and_unpaired_tool_results() {
        let (dir, s) = store("http://127.0.0.1:1/v1");
        let r = request(&s);
        assert!(r.validate().is_ok());
        let mut raw = serde_json::to_value(&r).unwrap();
        raw["endpoint"] = json!("https://evil.example");
        assert!(serde_json::from_value::<ModelRequest>(raw).is_err());
        let mut bad = r.clone();
        bad.tools[0].name = "shell".into();
        assert!(bad.validate().is_err());
        bad = r.clone();
        bad.messages[0].content = Some("x".repeat(24001));
        assert!(bad.validate().is_err());
        bad = r.clone();
        bad.messages[0] = Message {
            role: "tool".into(),
            content: Some("fake result".into()),
            tool_calls: vec![],
            tool_call_id: Some("unpaired".into()),
        };
        assert!(bad.validate().is_err());
        for body in [
            r#"{"choices":[{"finish_reason":"length","message":{"role":"assistant","content":"truncated"}}]}"#,
            r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null}}]}"#,
            r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":"c","type":"function","function":{"name":"shell","arguments":"{}"}}]}}]}"#,
        ] {
            assert!(normalize_response(&r, &serde_json::from_str(body).unwrap()).is_err());
        }
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn actual_http_tool_result_returns_to_native_model_with_usage_and_no_secret_return() {
        let (endpoint, rx, thread) = server(
            vec![
                ("200 OK".into(), TOOL.into()),
                ("200 OK".into(), TEXT.into()),
            ],
            Duration::ZERO,
        );
        let (dir, s) = store(&endpoint);
        let mut r = request(&s);
        let first = s.infer(r.clone(), || true).await.unwrap();
        assert_eq!(
            first["message"]["toolCalls"][0]["arguments"]["query"],
            "release"
        );
        assert_eq!(first["usage"]["totalTokens"], 14);
        r.call_id = uuid::Uuid::new_v4().to_string();
        r.messages
            .push(serde_json::from_value(first["message"].clone()).unwrap());
        r.messages.push(Message {
            role: "tool".into(),
            content: Some("{\"documentId\":\"selected\",\"excerpt\":\"release facts\"}".into()),
            tool_calls: vec![],
            tool_call_id: Some("call_fixture".into()),
        });
        let second = s.infer(r, || true).await.unwrap();
        let a = rx.recv().unwrap();
        let b = rx.recv().unwrap();
        assert!(a.starts_with("POST /v1/chat/completions "));
        assert!(a.contains("Bearer fixture-private-key"));
        assert!(a.contains("\"model\":\"fixture-model\""));
        assert!(b.contains("\"tool_call_id\":\"call_fixture\""));
        assert!(b.contains("release facts"));
        assert!(!first.to_string().contains("fixture-private-key"));
        assert!(!second.to_string().contains("fixture-private-key"));
        thread.join().unwrap();
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn redirects_auth_rate_limit_and_raw_errors_never_escape() {
        for (status, kind) in [
            ("302 Found", "unsupported"),
            ("401 Unauthorized", "auth"),
            ("429 Too Many Requests", "rate_limit"),
            ("500 Failure", "network"),
        ] {
            let (endpoint, _rx, thread) = server(
                vec![(
                    status.into(),
                    "{\"error\":\"private-response-and-key\"}".into(),
                )],
                Duration::ZERO,
            );
            let (dir, s) = store(&endpoint);
            let e = s.infer(request(&s), || true).await.unwrap_err();
            assert_eq!(e.kind, kind);
            assert!(!e.message.contains("private-response"));
            thread.join().unwrap();
            drop(s);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[tokio::test]
    async fn cancellation_before_registration_and_while_waiting_never_returns_a_late_plan() {
        let (endpoint, rx, thread) = server(
            vec![("200 OK".into(), TEXT.into())],
            Duration::from_millis(400),
        );
        let (dir, s) = store(&endpoint);
        let r = request(&s);
        s.cancel_call(&r.call_id);
        assert_eq!(s.infer(r, || true).await.unwrap_err().kind, "process");
        let r = request(&s);
        let id = r.call_id.clone();
        let task = {
            let s = s.clone();
            tokio::spawn(async move { s.infer(r, || true).await })
        };
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .await
            .unwrap();
        let start = std::time::Instant::now();
        s.cancel_call(&id);
        assert_eq!(task.await.unwrap().unwrap_err().kind, "process");
        assert!(start.elapsed() < Duration::from_millis(250));
        thread.join().unwrap();
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn configuration_fingerprint_survives_restart_and_change_cancels_pending_plan() {
        let (endpoint, rx, thread) = server(
            vec![("200 OK".into(), TEXT.into())],
            Duration::from_millis(300),
        );
        let (dir, s) = store(&endpoint);
        let before = s.fingerprint().unwrap();
        let r = request(&s);
        let task = {
            let s = s.clone();
            tokio::spawn(async move { s.infer(r, || true).await })
        };
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .await
            .unwrap();
        s.save(ModelSave {
            protocol: "openai-chat-completions".into(),
            endpoint,
            model: "different-model".into(),
            api_key: None,
        })
        .unwrap();
        assert_ne!(s.fingerprint().unwrap(), before);
        assert_eq!(task.await.unwrap().unwrap_err().kind, "process");
        let after = s.fingerprint().unwrap();
        drop(s);
        let reopened = ModelStore::open_with_vault(
            &dir.join("native.sqlite"),
            Arc::new(MemoryVault::default()),
        )
        .unwrap();
        assert_eq!(reopened.fingerprint().unwrap(), after);
        assert!(after.unwrap().len() == 64);
        drop(reopened);
        thread.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn absent_current_authorization_stops_before_network_or_vault() {
        let (dir, s) = store("http://127.0.0.1:1/v1");
        assert_eq!(
            s.infer(request(&s), || false).await.unwrap_err().kind,
            "process"
        );
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
