use super::*;

// The private edit and directions are needed by the scheduler only. All
// client projections expose progress without echoing either value.
pub(super) fn present_rewrite(t: &mut V) {
    remove(
        t,
        &[
            "ownerReactions",
            "reactionResolved",
            "openQuestion",
            "ownerQuestion",
            "priorOwnerAnswers",
            "requiresOwnerFact",
            "humanAccepted",
            "humanAssistance",
            "humanFollowUps",
            "decisionAnswerVersion",
        ],
    );
    if t.get("rewrite").is_some() {
        remove(t, &["rewrite"]);
        t["rewriting"] = json!(true);
    }
}

// A revision is a new review of the same reply. The model can supply only
// the body. Neither a previous decision nor a model call is dispatch authority.
impl Service {
    pub(super) fn begin_rewrite(&self, t: &V, a: &V, params: &V) -> Result<()> {
        let body = &params["replyText"];
        let args = &a["arguments"];
        valid(
            s(body).ends_with(MARKER) == s(&args["text"]).ends_with(MARKER),
            "请保留有效正文及原有的代回复标识。",
        )?;
        Self::check_rewrite_links(t, args, body)?;
        // Reuse the redraft transaction to retire the old call, reset context,
        // disable automatic delivery and advance the task version exactly once.
        self.inbox_action(
            &json!({"taskId":t["taskId"],"version":t["informationVersion"],
            "action":"redraft","note":""}),
        )?;
        let mut next = self.agent_task(s(&t["taskId"]))?;
        let target = args["parentMessageId"].as_str().unwrap_or(s(latest(t)));
        next["rewrite"] = json!({"approvalId":a["approvalId"],"text":body,
            "instruction":s(&params["instruction"]).trim(),"target":target});
        self.save_task(&next)
    }

    fn check_rewrite_links(t: &V, args: &V, body: &V) -> Result<()> {
        allow(
            items(&args["sourceDocumentIds"]).iter().all(|d| {
                t["documentEvidence"][s(d)]["sourceUrl"]
                    .as_str()
                    .is_some_and(|url| !url.is_empty() && s(body).contains(url))
            }),
            "请保留已引用的资料链接。",
        )
    }

    pub(super) fn rewrite_source(&self, t: &V, p: &V) -> Result<V> {
        let revision = &t["rewrite"];
        let a = self.a_rows(
            "SELECT approval_json FROM agent_approvals WHERE account_key=? AND task_id=? AND approval_id=?",
            [s(&t["accountKey"]),s(&t["taskId"]),s(&revision["approvalId"])],
        )?.pop().unwrap_or_default();
        let args = &a["arguments"];
        allow(
            a["status"] == "expired"
                && a["taskId"] == t["taskId"]
                && a["chatId"] == t["chatId"]
                && a["approvalId"] == revision["approvalId"]
                && a["policyId"] == p["policyId"]
                && a["policyVersion"] == p["version"]
                && a["digest"] == call_digest("messages_reply", args)
                // Only an answer or a private human review of this same
                // edit can advance its version without changing its source.
                && n(&a["informationVersion"]).checked_add(1)
                    .and_then(|v| v.checked_add(n(&revision["answerCount"])))
                    .and_then(|v| v.checked_add(n(&revision["reviewSteps"]))) == t["informationVersion"].as_i64()
                && draft_for_review(t)
                && reply_draft(t, p)
                && contains(&p["actions"], "reply")
                && t["autoRuleId"].is_null()
                && items(&t["pendingCalls"]).is_empty()
                && valid_reply_text(&revision["text"])
                && text(&revision["instruction"], 1000)
                && revision["target"] == args["parentMessageId"].as_str().unwrap_or(s(latest(t))),
            "草稿或授权已变化，请重新核对。",
        )?;
        self.check_draft_target(t, &a)?;
        Ok(a)
    }

    // On model failure, rebind the owner's last visible edit for review.
    // The same source and policy checks apply to success and recovery.
    pub(super) fn finish_rewrite(&self, current: &V, message: Option<&V>) -> Result<()> {
        self.agent_tx(|| {
            let mut t = current.clone();
            let p = self.agent_base(&t, None, false)?;
            let prior = self.rewrite_source(&t, &p)?;
            let mut args = prior["arguments"].clone();
            let previous = &t["rewrite"]["text"];
            let text = if let Some(m) = message {
                check(
                    reply_choice(m)?.is_null(),
                    "protocol",
                    "模型没有返回改写正文。",
                )?;
                let body = match items(&m["toolCalls"]) {
                    [] => &m["content"],
                    [call] if call["name"] == "messages_reply" && stable_id(&call["id"]) => {
                        let proposed = &call["arguments"];
                        validate_model_tool("messages_reply", proposed, self.now())?;
                        allow(
                            proposed["chatId"] == args["chatId"]
                                && proposed["parentMessageId"] == t["rewrite"]["target"]
                                && (items(&proposed["sourceDocumentIds"]).is_empty()
                                    || proposed["sourceDocumentIds"] == args["sourceDocumentIds"]),
                            "改写不能改变回复对象或引用来源。",
                        )?;
                        &proposed["text"]
                    }
                    _ => return fail("protocol", "改写只接受一条回复。"),
                };
                let clean = no_marker(body).trim();
                valid(valid_reply_text(body), "改写正文无效。")?;
                let suffix = if s(previous).ends_with(MARKER) {
                    MARKER
                } else {
                    ""
                };
                json!(format!("{clean}{suffix}"))
            } else {
                previous.clone()
            };
            Self::check_rewrite_links(&t, &args, &text)?;
            args["text"] = text;
            validate_tool("messages_reply", &args, self.now())?;
            let grant = self.authorize_tool(&t, "messages_reply", &args, &p)?;
            allow(
                grant["needsApproval"].is_string(),
                "改写后的回复需重新确认。",
            )?;
            let original = json!(no_marker(previous));
            remove(&mut t, &["rewrite"]);
            t["pendingCalls"] = json!([{"id":self.id(),"name":"messages_reply","arguments":args}]);
            // Retain only the bound plan required for manual edits. The private
            // instruction and the failed model output have no later use.
            self.save_context(
                s(&t["taskId"]),
                &json!([{"role":"assistant","content":null,"toolCalls":t["pendingCalls"]}]),
            )?;
            let mut approval = self.request_approval(
                &mut t,
                &p,
                "messages_reply",
                &args,
                s(&grant["needsApproval"]),
            )?;
            if message.is_none() {
                approval["rewriteFailed"] = json!(true);
            } else if no_marker(&args["text"]) != s(&original) {
                approval["previousDraft"] = original;
            }
            self.save_approval(&approval, s(&t["accountKey"]))
        })
    }
}
