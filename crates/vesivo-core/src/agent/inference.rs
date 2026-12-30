use super::*;
include!("http.rs");

/// Only the ordinary request and the final synthesis may propose tools.
#[derive(Clone, Copy)]
pub(super) enum ImageInput<'a> {
    Complete(&'a [V]),
    Cloud(&'a [V]),
    Observe { start: usize, parts: &'a [V] },
    Synthesize { covered: usize },
    FactReview,
}

fn local_stage(v: &V) -> bool {
    v.as_object().is_some_and(|o| o.len() == 2)
        && one_of(
            &v["stage"],
            &[
                "credential_not_started",
                "gate_wait",
                "metadata_check",
                "vault_call",
                "result_fence",
                "http_prepare",
                "http_wait_entered",
                "response_headers_received",
            ],
        )
        && one_of(
            &v["termination"],
            &["stopped", "deadline", "returned_error"],
        )
}
fn diagnostic_envelope(reply: &V) -> bool {
    reply["ok"] == false
        && reply.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "callId" | "ok" | "error" | "modelFingerprint" | "apiLocalDiagnostic"
                )
            })
        })
}
// Accept only the native bridge's closed error type for the current call.
// The provider's message, raw arguments and usage payload are never copied.
fn protocol_diagnostic(reply: &V, expected: &V) -> Option<ModelProtocolDiagnostic> {
    let error = &reply["error"];
    if !diagnostic_envelope(reply)
        || reply["callId"] != expected["callId"]
        || reply
            .get("modelFingerprint")
            .is_some_and(|fp| *fp != expected["modelFingerprint"])
        || error["kind"] != "protocol"
        || !error["message"].is_string()
        || !error["protocolDiagnostic"].is_string()
        || error.as_object()?.len() != 3
    {
        return None;
    }
    serde_json::from_value(error["protocolDiagnostic"].clone()).ok()
}
fn diagnostic(error: &V) -> V {
    let kind = s(&error["kind"]);
    let msg = s(&error["message"]);
    if let Some(raw) = msg
        .strip_prefix("模型服务返回 HTTP ")
        .and_then(|x| x.strip_suffix("，本轮请求未完成。"))
        && raw.len() == 3
        && let Ok(status) = raw.parse::<i64>()
        && status >= 100
        && !(200..300).contains(&status)
    {
        let expected = match status {
            401 | 403 => "auth",
            429 => "rate_limit",
            500..=599 => "network",
            _ => "unsupported",
        };
        if kind == expected {
            let mut out = json!({"diagnosticCode":format!("model_http_{status}"),"reason":format!("{msg}任务和已用额度已保留。")});
            if let Some(detail) = error.get("httpDiagnostic") {
                let ok = detail.as_object().is_some_and(|o| o.len() == 3)
                    && detail["httpStatus"] == status
                    && one_of(&detail["errorCode"], CODES)
                    && one_of(&detail["parameter"], PARAMETERS);
                out["httpDiagnostic"] = if ok {
                    detail.clone()
                } else {
                    json!({"httpStatus":status,"errorCode":"unknown","parameter":"unknown"})
                };
                if status == 422 && out["httpDiagnostic"]["errorCode"] == "model_unavailable" {
                    out["reason"] = json!(
                        "模型服务返回 HTTP 422，当前模型不可用。请核对服务要求的精确模型名称及当前凭据的模型访问权限。任务和已用额度已保留。"
                    )
                }
            }
            return out;
        }
    }
    if kind == "unsupported" {
        let code = match msg {
            "模型响应角色不符合当前协议。" => "model_response_role_invalid",
            "模型响应包含拒绝标记，计划未执行。" => "model_response_refusal",
            "当前接入模式不使用 API 密钥。" => "model_request_mode_not_api",
            _ => return V::Null,
        };
        return json!({"diagnosticCode":code,"reason":format!("{msg}任务和已用额度已保留。")});
    }
    if kind == "protocol" {
        for (phase, label) in [
            ("precontext", "准备上下文"),
            ("thread_start", "创建会话"),
            ("turn_start", "启动本轮"),
            ("stream", "等待事件"),
            ("final_check", "结束核对"),
        ] {
            for (key, value) in [
                ("dynamic_second_call", "收到第二个动态工具调用"),
                ("shape", "收到不符合约定的请求或事件"),
                ("usage", "未收到完整且相容的用量"),
                ("completion_missing", "缺少完成事件"),
                ("completion_repeated", "收到重复完成事件"),
                ("terminal", "工具调用结束状态不符合约定"),
                ("event_limit", "超过事件数量上限"),
                ("byte_limit", "超过消息字节上限"),
            ] {
                if msg == format!("本机 Codex 在{label}阶段{value}，计划未执行。") {
                    return json!({"diagnosticCode":format!("model_codex_protocol_{phase}_{key}"),"reason":msg});
                }
            }
        }
    }
    if kind != "auth" {
        return V::Null;
    }
    let (key, reason) = match msg {
        "暂时无法访问已保存的模型密钥。请检查钥匙串授权，或在设置中重新保存密钥。" => {
            (
                "model_auth_keychain_read",
                "模型凭据读取未完成，请核对系统钥匙串授权和模型设置。任务和已用额度已保留。",
            )
        }
        "无法读取本机密钥，请重新输入 API Key 并保存。" => (
            "model_auth_local_key_read",
            "无法读取本机密钥，请重新输入 API Key 并保存。任务和已用额度已保留。",
        ),
        "模型密钥不可用，请重新保存。" => (
            "model_auth_key_encoding",
            "模型凭据格式不可用，请在模型设置中重新保存。任务和已用额度已保留。",
        ),
        "模型服务未接受当前凭据或权限。" => (
            "model_auth_http_401_403",
            "模型服务返回了认证或权限拒绝，请核对模型设置中的凭据与访问权限。任务和已用额度已保留。",
        ),
        _ => {
            let Some((stage, term)) = msg
                .strip_prefix("模型凭据读取未完成（")
                .and_then(|m| m.strip_suffix("），模型请求未发送。"))
                .and_then(|m| m.split_once('/'))
            else {
                return V::Null;
            };
            if !matches!(
                stage,
                "not_started" | "gate_wait" | "metadata_check" | "vault_call" | "result_fence"
            ) {
                return V::Null;
            }
            let why = match term {
                "timeout" => "等待模型凭据超时，请检查模型设置。",
                "job_failure" => "模型凭据暂时无法读取。",
                _ if stage != "vault_call" => return V::Null,
                "returned_item_not_found" => "未找到已保存的模型密钥，请在模型设置中重新保存。",
                "returned_user_cancelled" => "模型凭据访问已取消。",
                "returned_other" if cfg!(windows) => {
                    "模型凭据读取失败，请检查本机存储权限和模型设置。"
                }
                "returned_interaction_not_allowed" => "系统未允许读取模型凭据，请核对钥匙串授权。",
                "returned_auth_failed" => "模型凭据的系统授权未通过，请核对钥匙串授权。",
                "returned_other" => "模型凭据读取失败，请核对系统钥匙串授权和模型设置。",
                _ => return V::Null,
            };
            return json!({"diagnosticCode":format!("model_auth_credential_{stage}_{term}"),"reason":format!("{why}任务和已用额度已保留。")});
        }
    };
    json!({"diagnosticCode":key,"reason":reason})
}
fn valid_usage(u: &V) -> bool {
    u.is_object()
        && ["promptTokens", "completionTokens", "totalTokens"]
            .iter()
            .all(|&k| u.get(k).is_none_or(|v| integer(v, 0, MAX_INT)))
        && u.get("totalTokens")
            .is_none_or(|total| n(total) >= n(&u["promptTokens"]) + n(&u["completionTokens"]))
}
fn patch_step(task: &mut V, id: &str, status: &str, msg: &str, at: i64) {
    let deleted = yes(&task["bodyDeleted"]);
    if let Some(step) = task
        .get_mut("steps")
        .and_then(V::as_array_mut)
        .and_then(|steps| steps.iter_mut().find(|step| step["stepId"] == id))
    {
        extend(step, json!({"status":status,"completedAtMs":at}));
        if !deleted {
            step["result"] = json!({"summary":msg})
        }
    }
}

impl Service {
    // Late diagnostics are metadata only, limited to calls cancelled by this
    // process. Never recreate a deleted row or replace successful usage.
    pub fn agent_local_diagnostic(&self, reply: &V) -> Result<()> {
        // A late transport annotation must never turn a client/user action
        // into a storage failure or revive a removed task.
        let _ = self.record_local_diagnostic(reply);
        Ok(())
    }
    fn record_local_diagnostic(&self, reply: &V) -> Result<()> {
        let id = s(&reply["callId"]);
        let standalone =
            reply.get("ok").is_none() && reply.as_object().is_some_and(|o| o.len() == 2);
        if !stable_id(&reply["callId"])
            || !local_stage(&reply["apiLocalDiagnostic"])
            || !(standalone || diagnostic_envelope(reply))
        {
            return Ok(());
        }
        let mut retired = self.agent.retired.borrow_mut();
        retired.retain(|(deadline, _)| *deadline > self.now());
        let Some(index) = retired.iter().position(|(_, reg)| reg["callId"] == id) else {
            return Ok(());
        };
        if reply
            .get("modelFingerprint")
            .is_some_and(|f| *f != retired[index].1["modelFingerprint"])
        {
            return Ok(());
        }
        let Some((_, reg)) = retired.remove(index) else {
            return Ok(());
        };
        let task = self.agent_task(s(&reg["taskId"]))?;
        if task["accountKey"] != self.active_key()?
            || task["accountKey"] != reg["accountKey"]
            || task["chatId"] != reg["chatId"]
            || yes(&task["bodyDeleted"])
            || !items(&task["steps"])
                .iter()
                .any(|x| x["stepId"] == id && x["name"] == "model")
        {
            return Ok(());
        }
        self.db.execute(
            "UPDATE agent_calls SET usage_json=json_set(coalesce(usage_json,'{}'),'$.apiLocalDiagnostic',json(?1))
             WHERE call_id=?2 AND task_id=?3 AND policy_id=?4 AND policy_version=?5
             AND status IN ('failed','interrupted')
             AND (usage_json IS NULL OR json_type(usage_json)='object')
             AND json_type(usage_json,'$.apiLocalDiagnostic') IS NULL
             AND coalesce(json_extract(usage_json,'$.known'),0)=0
             AND EXISTS(SELECT 1 FROM agent_tasks
                WHERE task_id=?3 AND account_key=?6 AND chat_id=?7)",
            params![reply["apiLocalDiagnostic"].to_string(),id,s(&reg["taskId"]),s(&reg["policyId"]),
                n(&reg["policyVersion"]),s(&reg["accountKey"]),s(&reg["chatId"])],
        )?;
        Ok(())
    }
    pub(super) fn infer(&self, t: &V, expected: &V, messages: &V, only: Option<&str>) -> Result<V> {
        self.infer_parts(t, expected, messages, only, ImageInput::Complete(&[]))
    }
    pub(super) fn infer_parts(
        &self,
        t: &V,
        expected: &V,
        messages: &V,
        only: Option<&str>,
        input: ImageInput,
    ) -> Result<V> {
        // Inspect exactly the data available for the first reply, after any
        // attachment batches. Never re-fetch an image or a cloud document.
        if !matches!(
            input,
            ImageInput::Complete(_) | ImageInput::Synthesize { .. }
        ) || !owner_decision_turn(t)
        {
            return self.infer_once(t, expected, messages, only, input, None);
        }
        let mut personal = yes(&t["requiresOwnerFact"]);
        let mut cited_answer = false;
        let mut context = None;
        if owner_decision::required(t, expected, messages) {
            let data = owner_decision::check_data(self, t, messages)?;
            let check = image_batches::with_context(
                json!([{"role":"system","content":OWNER_DECISION_PROMPT},{"role":"user"}]),
                data.clone(),
                &[],
            )?;
            let response = self.infer_once(t, expected, &check, only, input, None)?;
            self.agent_base(t, Some(expected), false)?;
            match owner_decision::assess(t, &check, &response)? {
                owner_decision::Outcome::SuggestNoReply => {
                    // Route through the scheduler's ordinary owner-confirmed
                    // skip. Never forward model-supplied flags or tool calls.
                    return Ok(json!({"role":"assistant","content":r#"{"skip":true}"#}));
                }
                owner_decision::Outcome::Hold(choice) => {
                    return Ok(json!({"role":"assistant","content":choice.to_string()}));
                }
                owner_decision::Outcome::Proceed {
                    personal: required,
                    cited_answer: cited,
                } => {
                    personal = required;
                    cited_answer = cited;
                }
            }
            context = Some(data);
        }
        let draft = reply_draft(t, expected);
        let requirement = context.is_some().then_some(personal && !draft);
        let mut message = self.infer_once(t, expected, messages, only, input, requirement)?;
        // Only an initial, review-only draft with an exact owner citation can
        // reconsider a fact question. Reuse the same attachment input and
        // ledger. The replacement still needs the independent review below.
        if cited_answer
            && draft
            && only == Some("messages_reply")
            && let Some(recheck) = owner_facts::recheck_question(messages, &message)?
        {
            match self.infer_once(t, expected, &recheck, only, input, None) {
                // The original combined input already succeeded. Do not
                // repartition it and repeat the whole turn for this extra pass.
                Err(e) if e.kind == "image_size" => return Ok(message),
                result => message = result?,
            }
        }
        self.polish_reply(t, messages, &mut message, draft)?;
        // Audit before any tool is queued, including a later reply after a
        // document lookup. Never put a rejected candidate in durable context.
        let candidates = owner_facts::candidates(&message, draft)?;
        if candidates.is_empty() {
            return Ok(message);
        }
        self.agent_base(t, Some(expected), false)?;
        let data = match context {
            Some(data) => data,
            None => owner_decision::check_data(self, t, messages)?,
        };
        for (candidate, reaction) in candidates {
            let review = owner_facts::review_input(&data, &candidate, reaction)?;
            let response =
                self.infer_once(t, expected, &review, None, ImageInput::FactReview, None)?;
            self.agent_base(t, Some(expected), false)?;
            if let Some(choice) = owner_facts::hold(t, &review, &response, personal)? {
                return Ok(json!({"role":"assistant","content":choice.to_string()}));
            }
        }
        Ok(message)
    }
    fn infer_once(
        &self,
        t: &V,
        expected: &V,
        messages: &V,
        only: Option<&str>,
        input: ImageInput,
        turn_requirement: Option<bool>,
    ) -> Result<V> {
        let p = self.agent_base(t, Some(expected), false)?;
        let sources = items(&t["imageSources"]);
        let cloud = matches!(&input, ImageInput::Cloud(_));
        let decision = messages[0]["content"] == OWNER_DECISION_PROMPT;
        let fact_review = matches!(input, ImageInput::FactReview);
        let (start, images, mut tools, staged) = match input {
            ImageInput::FactReview => {
                allow(
                    messages[0]["content"] == OWNER_FACT_REVIEW_PROMPT
                        && owner_decision_turn(t)
                        && !crate::topic::taken_over(&p, t),
                    "本人事实核对范围已变化。",
                )?;
                (sources.len(), &[][..], vec![], true)
            }
            ImageInput::Cloud(parts) => {
                self.check_cloud_grant(t)?;
                allow(
                    parts.len() <= 1
                        && messages[0]["content"] == crate::cloud::OBSERVE
                        && parts.iter().all(|part| {
                            has(&t["cloudSources"], &part["messageId"])
                                && vision::jpeg(s(&part["jpeg"]))
                        }),
                    "云文档分段输入无效。",
                )?;
                (0, parts, vec![], true)
            }
            ImageInput::Complete(parts) => {
                allow(sources.len() == parts.len(), "图片不完整，已停止生成回复。")?;
                (0, parts, tools(only), false)
            }
            ImageInput::Observe { start, parts } => {
                allow(
                    !parts.is_empty() && messages[0]["content"] == vision::OBSERVE,
                    "图片分析范围无效。",
                )?;
                (start, parts, vec![], true)
            }
            ImageInput::Synthesize { covered } => {
                allow(
                    covered > 0 && covered == sources.len(),
                    "图片分析尚未全部完成。",
                )?;
                (covered, &[][..], tools(only), true)
            }
        };
        if decision {
            allow(
                owner_decision::required(t, &p, messages),
                "本人决定的判断范围已变化。",
            )?;
            tools.clear();
        }
        if let Some(job) = t.get("delegationAnalysis") {
            allow(
                images.is_empty()
                    && !staged
                    && items(messages).len() == 2
                    && is_delegation_prompt(s(&messages[0]["content"]))
                    && job["promptHash"] == text_hash(&messages[0]["content"])
                    && job["inputHash"] == text_hash(&messages[1]["content"]),
                "委托分析输入已变化。",
            )?;
            tools.clear();
        }
        if !t["extraction"].is_null() {
            allow(
                images.is_empty()
                    && !staged
                    && messages[0]["content"] == TASK_EXTRACTION_PROMPT
                    && t["extraction"]["inputHash"] == text_hash(&messages[1]["content"]),
                "任务识别输入已变化。",
            )?;
            tools.clear();
        }
        if !t["cloudGeneration"].is_null() && t["focusAnalysis"].is_null() {
            tools.retain(|tool| {
                tool["name"] == "messages_reply"
                    || contains(&p["actions"], "search_documents")
                        && matches!(s(&tool["name"]), "documents_read" | "documents_search")
            });
        }
        if crate::topic::taken_over(&p, t) {
            tools.retain(|tool| tool["name"] != "messages_reply");
        }
        allow(
            (cloud
                || sources
                    .get(start..start.saturating_add(images.len()))
                    .is_some_and(|ids| {
                        ids.iter().eq(images.iter().map(|part| &part["messageId"]))
                    }))
                && vision::fits(
                    images
                        .iter()
                        .map(|part| (s(&part["messageId"]), s(&part["jpeg"]))),
                ),
            "图片与当前消息不一致，已停止处理。",
        )?;
        let input_limit =
            if t["review"].is_object() && messages[0]["content"] == REPLY_REVIEW_PROMPT {
                REPLY_REVIEW_BYTES
            } else {
                MODEL_BYTES
            };
        allow(
            json!({"messages":messages,"tools":tools}).to_string().len() <= input_limit,
            "必要上下文已达到本次模型传输上限，请缩小任务范围。",
        )?;
        let id = self.id();
        let task_id = s(&t["taskId"]);
        let manual = yes(&t["learning"]["manual"]);
        let base = json!({"callId":id,"taskId":task_id,"accountKey":t["accountKey"],"chatId":t["chatId"],"policyId":p["policyId"],"policyVersion":p["version"],"modelFingerprint":p["modelFingerprint"]});
        self.agent_tx(|| {
            let mut pol = self.agent_base(t, Some(&p), false)?;
            let mut task = self.agent_task(task_id)?;
            // Multi-step writers can yield to a tool or resume after a
            // restart. Carry only the requirement, never a model verdict
            // or quote. The first writer of each new turn replaces it.
            if let Some(required) = turn_requirement {
                if required {
                    task["requiresOwnerFact"] = json!(true);
                } else {
                    remove(&mut task, &["requiresOwnerFact"]);
                }
            }
            inc(&mut pol["usage"], "modelCalls", 1);
            inc(&mut task["usage"], "modelCalls", 1);
            if !manual {
                self.save_policy(&pol)?
            }
            self.register_model_call(&base)?;
            push(
                &mut task["steps"],
                json!({"stepId":id,"name":"model","status":"running","startedAtMs":self.now()}),
            )?;
            self.save_task(&task)
        })?;
        // The native model router independently checks this snapshot before
        // retrieving any credentials or starting a provider invocation.
        if decision || fact_review {
            self.agent.image_request.replace(
                json!({"decision":true,"factReview":fact_review,"taskId":task_id,"callId":id,
                "start":start,"count":images.len(),"inputHash":sha256(s(&messages[1]["content"]))}),
            );
        } else if !images.is_empty() && t["learning"].is_object() {
            // The native gate sees a transient digest, never image data or
            // resource keys in the task. Bind exact bytes and input to this call.
            self.agent
                .image_request
                .replace(json!({"learning":true,"taskId":task_id,"callId":id,
                    "inputHash":sha256(s(&messages[1]["content"])),
                    "imageHash":vision::binding(images.iter().map(|part|
                        (s(&part["messageId"]), s(&part["jpeg"]))))}));
        } else if cloud {
            self.agent.image_request.replace(json!({"cloud":true,"taskId":task_id,"callId":id,
                "inputHash":sha256(s(&messages[1]["content"])),"imageHash":digest(&json!(images))}));
        } else if staged {
            self.agent.image_request.replace(
                json!({"taskId":task_id,"callId":id,"start":start,"count":images.len(),
                "inputHash":sha256(s(&messages[1]["content"]))}),
            );
        }
        let published = self.progress();
        self.agent.image_request.take();
        published?;
        let remaining = self.agent.deadline.map(|d| d - self.now()).unwrap_or(60000);
        let mut request = merged(
            base.clone(),
            &json!({"messages":messages,"tools":tools,"timeoutMs":remaining.min(60000)}),
        );
        // Keep the local approval digest bound to the route. Only the
        // provider's original schema is suitable for a later model turn.
        for line in request["messages"].as_array_mut().into_iter().flatten() {
            for call in line
                .get_mut("toolCalls")
                .and_then(V::as_array_mut)
                .into_iter()
                .flatten()
            {
                if call["name"] == "messages_reply" {
                    remove(&mut call["arguments"], &["threadId"]);
                }
            }
        }
        if !images.is_empty() {
            request["images"] = V::Array(images.to_vec());
        }
        self.run_registered_model(Some(t), base, request)
    }

    // Memory organization has no conversation, task or chat policy to charge.
    // It still uses the same call ledger, transport, usage and reply checks.
    pub(super) fn register_model_call(&self, base: &V) -> Result<()> {
        let init = one_of(&self.model["protocol"], &["chatgpt", "codex-app-server"])
            .then(|| json!({"protocol":self.model["protocol"],"known":false}).to_string());
        self.db.execute(
            "INSERT INTO agent_calls VALUES (?,?,?,?,'running',0,?,?)",
            params![
                s(&base["callId"]),
                s(&base["taskId"]),
                s(&base["policyId"]),
                n(&base["policyVersion"]),
                init,
                self.now()
            ],
        )?;
        Ok(())
    }

    pub(super) fn run_registered_model(
        &self,
        owner_task: Option<&V>,
        base: V,
        request: V,
    ) -> Result<V> {
        let p = &base;
        let id = s(&base["callId"]).to_owned();
        let codex = one_of(&self.model["protocol"], &["chatgpt", "codex-app-server"]);
        let image_count = items(&request["images"]).len();
        let result = if n(&request["timeoutMs"]) < 1000 || self.cancelled() {
            Err(safe_error("process"))
        } else {
            self.host.call("model", request)
        };
        let interrupted = result.is_err();
        let reply = match result {
            Ok(v) => v,
            Err(e) => {
                if owner_task.is_some() && !codex && e.kind == "process" {
                    let mut retired = self.agent.retired.borrow_mut();
                    while retired.len() >= 64 {
                        retired.pop_front();
                    }
                    retired.push_back((self.now() + 5000, base.clone()));
                }
                json!({"callId":id,"ok":false,"error":{"kind":e.kind}})
            }
        };
        let success = yes(&reply["ok"])
            && reply["callId"] == id
            && reply["modelFingerprint"] == p["modelFingerprint"]
            && reply["message"]["role"] == "assistant"
            && reply.to_string().len() <= 131072;
        let usage = &reply["usage"];
        let coherent = success && valid_usage(usage);
        let known = coherent && usage.get("totalTokens").is_some();
        let mut error = None;
        let mut ledger = if coherent {
            selected(usage, &["promptTokens", "completionTokens", "totalTokens"])
        } else {
            json!({})
        };
        if codex {
            ledger["protocol"] = self.model["protocol"].clone()
        }
        if codex || !known && (success || coherent) {
            ledger["known"] = json!(known)
        }
        if success && !coherent {
            for k in ["promptTokens", "completionTokens"] {
                if integer(&usage[k], 0, MAX_INT) {
                    ledger[k] = usage[k].clone()
                }
            }
        }
        let protocol_problem = if success {
            (!coherent).then_some(ModelProtocolDiagnostic::UsageInconsistent)
        } else {
            protocol_diagnostic(&reply, p)
        };
        if let Some(code) = protocol_problem
            && self.diagnostic_logging_enabled()
        {
            ledger["diagnosticCode"] = json!(code);
            ledger["known"] = json!(false);
        }
        if !success {
            let source = if reply["ok"] == false && reply["callId"] == id {
                &reply["error"]
            } else {
                &V::Null
            };
            let kind = source["kind"].as_str().map(safe_kind).unwrap_or("protocol");
            let diag = diagnostic(source);
            if !diag.is_null() {
                extend(
                    &mut ledger,
                    selected(&diag, &["diagnosticCode", "httpDiagnostic"]),
                );
                ledger["known"] = json!(false);
            }
            if !codex
                && reply["callId"] == id
                && reply["ok"] == false
                && reply
                    .get("modelFingerprint")
                    .is_none_or(|f| *f == p["modelFingerprint"])
                && diagnostic_envelope(&reply)
                && local_stage(&reply["apiLocalDiagnostic"])
            {
                ledger["apiLocalDiagnostic"] = reply["apiLocalDiagnostic"].clone();
            }
            let reason = diag["reason"].as_str().unwrap_or_else(|| {
                if kind == "auth" {
                    "模型凭据或访问权限需要核对，请检查模型设置。任务和已用额度已保留。"
                } else {
                    safe_reason(kind)
                }
            });
            // Only an explicit rejection for size is safe to repartition.
            // No replay on network/DPoP failures or ambiguous model output.
            let oversized = image_count > 0
                && diagnostic_envelope(&reply)
                && reply
                    .get("modelFingerprint")
                    .is_none_or(|f| *f == p["modelFingerprint"])
                && (diag["diagnosticCode"] == "model_http_413"
                    || matches!(
                        s(&diag["diagnosticCode"]),
                        "model_http_400" | "model_http_422"
                    ) && diag["httpDiagnostic"]["errorCode"] == "context_length_exceeded");
            let reason = if oversized && image_count > 1 {
                "本批图片超出模型请求容量，将拆分处理。".to_owned()
            } else if image_count > 0
                && (matches!(
                    s(&diag["diagnosticCode"]),
                    "model_http_400" | "model_http_413" | "model_http_415" | "model_http_422"
                ) || kind == "unsupported" && diag.is_null())
            {
                "模型未接受图文请求，请检查所选模型是否支持图片及图片大小限制。本轮未发送回复。"
                    .to_owned()
            } else {
                reason.to_owned()
            };
            error = Some(Error::new(
                if oversized { "image_size" } else { kind },
                reason,
            ));
        } else if !coherent {
            error = Some(Error::new("protocol", safe_reason("protocol")))
        } else if !known {
            error = Some(Error::new(
                "permission",
                "模型未报告完整用量，未执行本轮计划。请核对模型服务后重试。",
            ))
        }
        self.agent_tx(|| {
            let status = if interrupted {
                "interrupted"
            } else if coherent {
                "completed"
            } else {
                "failed"
            };
            self.db.execute(
                "UPDATE agent_calls SET status=?,usage_json=? WHERE call_id=?",
                params![
                    status,
                    (ledger != json!({})).then(|| ledger.to_string()),
                    id
                ],
            )?;
            let Some(t) = owner_task else {
                return Ok(());
            };
            let mut task = self.agent_task(s(&t["taskId"]))?;
            let mut policy = if yes(&t["learning"]["manual"]) {
                V::Null
            } else {
                self.policy(s(&t["accountKey"]), s(&t["chatId"]))?
            };
            if !policy.is_null() && policy["policyId"] == p["policyId"] {
                if known {
                    inc(&mut policy["usage"], "tokens", n(&ledger["totalTokens"]))
                } else {
                    self.count_missing(&mut policy, "policy")?
                }
                self.save_policy(&policy)?;
            }
            if task.is_null() {
                return Ok(());
            }
            if known {
                inc(&mut task["usage"], "tokens", n(&ledger["totalTokens"]))
            } else {
                self.count_missing(&mut task, "task")?;
                if (coherent || codex)
                    && task["informationVersion"] == t["informationVersion"]
                    && !final_state(&task)
                    && !yes(&task["bodyDeleted"])
                {
                    task["pendingCalls"] = json!([]);
                    task["result"] = V::Null;
                }
            }
            for (field, key) in [
                ("promptTokens", "reportedPromptTokens"),
                ("completionTokens", "reportedCompletionTokens"),
            ] {
                if let Some(tokens) = ledger[field].as_i64() {
                    inc(&mut task["usage"], key, tokens)
                }
            }
            let msg = if known {
                "模型推理已返回，用量已记录。"
            } else if coherent {
                "模型未报告完整用量，未执行本轮计划。"
            } else {
                error
                    .as_ref()
                    .map(|e| e.message.as_str())
                    .unwrap_or(safe_reason("protocol"))
            };
            patch_step(
                &mut task,
                &id,
                if known {
                    "completed"
                } else if self.cancelled() {
                    "cancelled"
                } else {
                    "failed"
                },
                msg,
                self.now(),
            );
            self.save_task(&task)
        })?;
        if let Some(e) = error {
            return Err(e);
        }
        Ok(reply["message"].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_false_totals() {
        assert!(valid_usage(
            &json!({"promptTokens":2,"completionTokens":1,"totalTokens":3})
        ));
        assert!(valid_usage(&json!({"promptTokens":1})));
        for v in [
            json!({"promptTokens":2,"completionTokens":2,"totalTokens":3}),
            json!({"totalTokens":-1}),
            json!({"promptTokens":0.5}),
            json!({"totalTokens":9007199254740992_i64}),
        ] {
            assert!(!valid_usage(&v))
        }
    }
    #[test]
    fn protocol_diagnostics_require_a_closed_failure_for_the_same_call_and_model() {
        let expected = json!({"callId":"bound","modelFingerprint":"model"});
        let failure = json!({"callId":"bound","ok":false,"error":{"kind":"protocol","message":"never copied","protocolDiagnostic":"model_tool_arguments_invalid"}});
        assert_eq!(
            protocol_diagnostic(&failure, &expected),
            Some(ModelProtocolDiagnostic::ToolArgumentsInvalid)
        );
        for patch in [
            json!({"callId":"other"}),
            json!({"modelFingerprint":"other"}),
            json!({"ok":true}),
            json!({"extra":"secret"}),
        ] {
            assert_eq!(
                protocol_diagnostic(&merged(failure.clone(), &patch), &expected),
                None
            );
        }
        for patch in [
            json!({"kind":"auth"}),
            json!({"raw":"secret"}),
            json!({"protocolDiagnostic":"model_arbitrary_private_string"}),
            json!({"protocolDiagnostic":{"model_tool_arguments_invalid":null}}),
        ] {
            let mut reply = failure.clone();
            extend(&mut reply["error"], patch);
            assert_eq!(protocol_diagnostic(&reply, &expected), None);
        }
    }
    #[test]
    fn closed_diagnostics() {
        let mut err = json!({"kind":"unsupported","message":"模型服务返回 HTTP 422，本轮请求未完成。","httpDiagnostic":{"httpStatus":422,"errorCode":"model_unavailable","parameter":"model"}});
        assert_eq!(diagnostic(&err)["diagnosticCode"], "model_http_422");
        err["httpDiagnostic"]["raw"] = json!("secret");
        assert_eq!(diagnostic(&err)["httpDiagnostic"]["errorCode"], "unknown");
        assert!(!diagnostic(&err).to_string().contains("secret"));
        err["kind"] = json!("auth");
        assert!(diagnostic(&err).is_null());
        let err = json!({"kind":"auth","message":"模型凭据读取未完成（vault_call/returned_user_cancelled），模型请求未发送。"});
        assert_eq!(
            diagnostic(&err)["diagnosticCode"],
            "model_auth_credential_vault_call_returned_user_cancelled"
        );
    }
}
