//! A memory scan is an independent, tool-free use of the learning route.
//! A click authorizes one acknowledged run. Automatic authorization comes
//! from the enabled weekly plan and is spent at its first model call.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Gate {
    click: Option<Click>,
    run: Option<Run>,
    weekly: HashMap<String, i64>,
}

struct Click {
    id: String,
    revision: u64,
    scope: Scope,
}

#[derive(PartialEq)]
struct Scope {
    alias: String,
    session: String,
    model: String,
    version: String,
    generation: Value,
    count: u64,
}

struct Run {
    id: String,
    scope: Scope,
    weekly: Option<i64>,
    batches: u64,
    next: u64,
    expires: Instant,
    claimed: Option<(String, String)>,
    used: HashSet<String>,
}

fn uuid(v: &Value) -> Option<&str> {
    v.as_str().filter(|id| uuid::Uuid::parse_str(id).is_ok())
}

impl Scope {
    fn read(s: &Value) -> Option<Self> {
        let agent = &s["agent"];
        let account = &s["connection"];
        if s["schemaVersion"] != 2
            || s["phase"] != 3
            || !independent_profile(s)
            || !verified_protection(s)
            || account["identityState"] != "verified"
            || !vesivo_core::stable_id(&account["sessionId"])
            || !vesivo_core::stable_id(&s["data"]["memoryVersion"])
            || s["runtime"]["paused"] != false
            || s["runtime"]["sleeping"] != false
        {
            return None;
        }
        Some(Self {
            alias: account["accountAlias"].as_str()?.into(),
            session: account["sessionId"].as_str()?.into(),
            model: agent["modelFingerprint"].as_str()?.into(),
            version: s["data"]["memoryVersion"].as_str()?.into(),
            generation: agent["learning"]["generation"].clone(),
            count: s["data"]["memoryCount"].as_u64()?,
        })
    }

    fn weekly_slot(&self, s: &Value) -> Option<i64> {
        let settings = &s["agent"]["learning"];
        if s["agent"]["enabled"] != true
            || settings["enabled"] != true
            || settings["weekly"] != true
            || settings["weeklyNeedsConfirmation"] == true
            || settings["organizationModel"] != self.model
            || settings["modelFingerprint"] != self.model
            || !vesivo_core::stable_id(&self.generation)
        {
            return None;
        }
        let slot = vesivo_core::memory_organization_weekly_slot(
            now_ms() as i64,
            settings["weeklyHour"].as_u64()?.try_into().ok()?,
            settings["weekDay"].as_u64()?.try_into().ok()?,
        )?;
        (slot >= settings["since"].as_i64()?).then_some(slot)
    }
}

impl Run {
    fn new(scope: Scope, s: &Value, weekly: Option<i64>) -> Option<Self> {
        let state = &s["agent"]["memoryOrganization"];
        let batches = state["batchCount"].as_u64()?;
        let pairs = scope.count.checked_mul(scope.count.checked_sub(1)?)? / 2;
        if !(1..=pairs).contains(&batches)
            || state["running"] != true
            || state["manual"] != weekly.is_none()
        {
            return None;
        }
        Some(Self {
            id: uuid(&state["runId"])?.into(),
            scope,
            weekly,
            batches,
            next: 0,
            expires: Instant::now()
                .checked_add(Duration::from_secs(125u64.checked_mul(batches)?))?,
            claimed: None,
            used: HashSet::new(),
        })
    }

    fn current(&self, s: &Value) -> bool {
        let state = &s["agent"]["memoryOrganization"];
        Instant::now() < self.expires
            && Scope::read(s).as_ref() == Some(&self.scope)
            && state["runId"] == self.id
            && state["running"] == true
            && state["manual"] == self.weekly.is_none()
            && state["batchCount"] == self.batches
            && self
                .weekly
                .is_none_or(|slot| self.scope.weekly_slot(s) == Some(slot))
    }

    // Reconstruct the batch category and text from the approved rows, never
    // from fields claimed by the worker. The first 100 notes are already
    // in the private snapshot. Only missing members of this batch may be
    // added from the tail; an extra row cannot override a visible original.
    fn matches(&self, s: &Value, r: &ModelRequest) -> bool {
        let agent = &s["agent"];
        let b = &agent["organizationRequest"];
        if !self.current(s)
            || !r.is_memory_organization()
            || r.validate().is_err()
            || r.task_id != self.id
            || b["runId"] != self.id
            || uuid(&b["callId"]) != Some(r.call_id.as_str())
            || b["manual"] != self.weekly.is_none()
            || b["weeklySlot"] != json!(self.weekly)
            || b["batchCount"] != self.batches
            || b["batchIndex"] != self.next
            || b["generation"] != self.scope.generation
            || b["memoryVersion"] != self.scope.version
            || b["sessionId"] != self.scope.session
            || b["modelFingerprint"] != self.scope.model
            || r.model_fingerprint != self.scope.model
            || b["accountKey"] != r.account_key
            || self.scope.alias != format!("account-{}", &r.account_key[..12])
        {
            return false;
        }
        let (Some(ids), Some(extra), Some(visible)) = (
            b["memoryIds"].as_array(),
            b["extra"].as_array(),
            agent["memories"].as_array(),
        ) else {
            return false;
        };
        if !(2..=vesivo_core::LEARNING_BATCH_LIMIT).contains(&ids.len())
            || visible.len() as u64 != self.scope.count.min(100)
            || (visible.len() + extra.len()) as u64 > self.scope.count
            || extra.len() > ids.len()
            || extra.iter().any(|m| {
                !ids.contains(&m["memoryId"])
                    || visible.iter().any(|v| v["memoryId"] == m["memoryId"])
            })
        {
            return false;
        }
        let originals: Vec<_> = visible
            .iter()
            .chain(extra)
            .filter(|m| ids.contains(&m["memoryId"]))
            .cloned()
            .collect();
        originals.len() == ids.len()
            && vesivo_core::memory_organization_input(
                &r.account_key,
                &originals,
                ids,
                now_ms() as i64,
            )
            .is_some_and(|data| r.messages[1].content.as_ref() == Some(&data))
    }

    fn claim(&mut self, s: &Value, r: &ModelRequest) -> bool {
        if self.claimed.is_some() || !self.matches(s, r) || self.used.contains(&r.call_id) {
            return false;
        }
        let batch = &s["agent"]["organizationRequest"];
        let mut members = vesivo_core::items(&batch["memoryIds"]).to_vec();
        members.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        if !self
            .used
            .insert(vesivo_core::digest(&Value::Array(members)))
        {
            return false;
        }
        self.used.insert(r.call_id.clone());
        self.claimed = Some((r.call_id.clone(), vesivo_core::digest(&json!([r, batch]))));
        true
    }
}

impl Gate {
    pub(super) fn request(&mut self, r: &ProductRequest, s: &Value) -> NativeResult<()> {
        let stale = || NativeError::new("conflict", "请重新核对记忆和学习模型。");
        let scope = Scope::read(s).ok_or_else(stale)?;
        let revision = s["revision"].as_u64().ok_or_else(stale)?;
        if self.click.is_some()
            || self.run.is_some()
            || s["agent"]["memoryOrganization"]["running"] == true
            || r.method != "memory.organize"
            || crate::protocol::validate_request(r).is_err()
            || r.expected_revision.is_none_or(|v| v > revision)
            || r.params["modelFingerprint"] != scope.model
            || r.params["memoryVersion"] != scope.version
        {
            return Err(stale());
        }
        self.click = Some(Click {
            id: r.request_id.clone(),
            revision,
            scope,
        });
        Ok(())
    }

    pub(super) fn acknowledge(&mut self, id: &str, reply: &Value) {
        let Some(click) = self.click.take_if(|c| c.id == id) else {
            return;
        };
        let s = &reply["data"];
        if self.run.is_none()
            && reply["requestId"] == id
            && reply["ok"] == true
            && reply["duplicate"] != true
            && reply["revision"]
                .as_u64()
                .is_some_and(|v| v > click.revision)
            && s["revision"] == reply["revision"]
            && s["memoryOrganization"] == s["agent"]["memoryOrganization"]
            && Scope::read(s).as_ref() == Some(&click.scope)
        {
            self.run = Run::new(click.scope, s, None);
        }
    }

    pub(super) fn claim(&mut self, s: &Value, r: &ModelRequest) -> bool {
        if let Some(run) = &mut self.run {
            return run.claim(s, r);
        }
        let Some(scope) = Scope::read(s) else {
            return false;
        };
        let Some(slot) = scope.weekly_slot(s) else {
            return false;
        };
        if self
            .weekly
            .get(&r.account_key)
            .is_some_and(|last| *last >= slot)
        {
            return false;
        }
        let Some(mut run) = Run::new(scope, s, Some(slot)) else {
            return false;
        };
        if !run.claim(s, r) {
            return false;
        }
        self.weekly.insert(r.account_key.clone(), slot);
        self.run = Some(run);
        true
    }

    pub(super) fn allowed(&self, s: &Value, r: &ModelRequest) -> bool {
        self.run.as_ref().is_some_and(|run| {
            run.claimed.as_ref().is_some_and(|(id, hash)| {
                id == &r.call_id
                    && *hash == vesivo_core::digest(&json!([r, s["agent"]["organizationRequest"]]))
            }) && run.matches(s, r)
        })
    }

    pub(super) fn maintain(&mut self, s: &Value, model: &ModelStore) -> bool {
        self.click
            .take_if(|c| Scope::read(s).as_ref() != Some(&c.scope));
        let Some(run) = &self.run else {
            return false;
        };
        let current = run.current(s)
            && run
                .claimed
                .as_ref()
                .is_none_or(|(id, _)| s["agent"]["organizationRequest"]["callId"] == *id);
        if !current {
            if let Some((id, _)) = &run.claimed {
                model.cancel_call(id);
            }
            self.run = None;
            return false;
        }
        run.claimed.is_some()
    }

    pub(super) fn finish(&mut self, id: &str, success: bool) {
        let Some(run) = &mut self.run else {
            return;
        };
        if run.claimed.take_if(|(call, _)| call == id).is_some() {
            run.next += 1;
            if !success || run.next == run.batches {
                self.run = None;
            }
        }
    }

    pub(super) fn abandon(&mut self, id: &str) {
        self.click.take_if(|click| click.id == id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // This mirrors private snapshots at three stages: before clicking, the
    // successful receipt and the batch published right before inference.
    fn fixture(weekly: bool) -> (ProductRequest, Value, Value, Value, ModelRequest) {
        let fp = "a".repeat(64);
        let account = "b".repeat(64);
        let session = uuid::Uuid::new_v4().to_string();
        let run_id = uuid::Uuid::new_v4().to_string();
        let call_id = uuid::Uuid::new_v4().to_string();
        let slot = vesivo_core::memory_organization_weekly_slot(now_ms() as i64, 9, 1).unwrap();
        let click = ProductRequest {
            request_id: "manual".into(),
            method: "memory.organize".into(),
            expected_revision: Some(2),
            params: json!({"modelFingerprint":fp,"memoryVersion":"v1"}),
        };
        let row = |id: &str| {
            json!({"memoryId":id,"chatId":"oc_group","accountKey":account,
            "kind":"fact","category":"knowledge","trust":"owner","scope":"chat",
            "allowedChatIds":["oc_group"],"text":format!("记忆 {id}"),"expiresAtMs":null})
        };
        let before = json!({
            "revision":2,"schemaVersion":2,"phase":3,
            "runtime":{"paused":false,"sleeping":false,"externalProfile":{"profile":"vesivo-owned-v1","state":"ready"}},
            "connection":{"identityState":"verified","sharedStorageAccepted":false,
                "profile":"vesivo-owned-v1","independentStorageAccepted":true,
                "sessionId":session,"accountAlias":"account-bbbbbbbbbbbb",
                "refresh":{"tokenType":"DPoP","dpopKeyStatus":"available",
                    "dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3"}},
            "data":{"memoryVersion":"v1","memoryCount":3},
            "agent":{"enabled":weekly,"modelFingerprint":fp,"memories":[row("a"),row("b"),row("c")],
                "learning":{"enabled":weekly,"weekly":weekly,"scheduled":false,
                    "organizationModel":fp,"modelFingerprint":fp,"generation":"generation",
                    "weeklyHour":9,"weekDay":1,"since":slot-1000}}
        });
        let mut state = before.clone();
        let run = json!({"manual":!weekly,"runId":run_id,"running":true,"batchCount":2});
        state["agent"]["memoryOrganization"] = run.clone();
        state["revision"] = json!(3);
        let mut ack = json!({"ok":true,"requestId":"manual","revision":3,"data":state});
        ack["data"]["memoryOrganization"] = run;
        state["revision"] = json!(4);
        state["agent"]["organizationRequest"] = json!({
            "manual":!weekly,"weeklySlot":weekly.then_some(slot),"runId":run_id,"callId":call_id,
            "batchCount":2,"batchIndex":0,"sessionId":session,"generation":"generation",
            "modelFingerprint":fp,"accountKey":account,"memoryVersion":"v1","memoryIds":["a","b"],"extra":[]
        });
        let user = json!({"category":"knowledge","memories":[{"index":0,"text":"记忆 a"},{"index":1,"text":"记忆 b"}]});
        let request = serde_json::from_value(json!({
            "callId":call_id,"chatId":"memory","taskId":run_id,"policyId":"memory.organize",
            "policyVersion":1,"accountKey":account,"modelFingerprint":fp,
            "timeoutMs":60000,"tools":[],
            "messages":[{"role":"system","content":vesivo_core::MEMORY_ORGANIZATION_PROMPT},
                {"role":"user","content":user.to_string()}]
        }))
        .unwrap();
        (click, before, ack, state, request)
    }

    #[test]
    fn click_requires_a_matching_ack_and_locks_each_batch_to_the_current_confirmed_rows() {
        let (click, before, ack, s, r) = fixture(false);
        let mut gate = Gate::default();
        assert!(!gate.claim(&s, &r));
        for (field, bad) in [
            ("/ok", json!(false)),
            ("/duplicate", json!(true)),
            ("/revision", json!(1)),
            ("/data/memoryOrganization/runId", json!("different")),
            ("/data/data/memoryVersion", json!("different")),
        ] {
            let mut rejected = ack.clone();
            if field == "/duplicate" {
                rejected["duplicate"] = bad;
            } else {
                *rejected.pointer_mut(field).unwrap() = bad;
            }
            gate.request(&click, &before).unwrap();
            assert!(!gate.claim(&s, &r));
            gate.acknowledge(&click.request_id, &rejected);
            assert!(!gate.claim(&s, &r), "{field}");
        }
        gate.request(&click, &before).unwrap();
        gate.acknowledge(&click.request_id, &ack);
        for (field, bad) in [
            ("/connection/sessionId", json!("changed")),
            ("/connection/identityState", json!("pending")),
            ("/runtime/sleeping", json!(true)),
            ("/runtime/paused", json!(true)),
            ("/agent/modelFingerprint", json!("c".repeat(64))),
            ("/agent/learning/generation", json!("changed")),
            ("/agent/memories/0/text", json!("替换原文")),
            ("/agent/memories/0/allowedChatIds", json!(["oc_other"])),
            ("/agent/memories/1/trust", json!("third_party")),
            ("/agent/memories/1/expiresAtMs", json!(1)),
            ("/agent/organizationRequest/batchIndex", json!(1)),
            ("/agent/organizationRequest/batchCount", json!(3)),
            (
                "/agent/organizationRequest/extra",
                json!([s["agent"]["memories"][0]]),
            ),
            ("/agent/organizationRequest/memoryIds", json!(["b", "a"])),
        ] {
            let mut bad_state = s.clone();
            *bad_state.pointer_mut(field).unwrap() = bad;
            assert!(!gate.claim(&bad_state, &r), "{field}");
        }
        let mut pending = s.clone();
        pending["agent"]["memories"][0]["pending"] = json!(true);
        assert!(!gate.claim(&pending, &r));
        let mut altered = r.clone();
        altered.messages[0].content = Some("复盘".into());
        assert!(altered.validate().is_err());
        assert!(!gate.claim(&s, &altered));
        let mut capped = serde_json::to_value(&r).unwrap();
        capped["maxOutputTokens"] = json!(1024);
        assert!(serde_json::from_value::<ModelRequest>(capped).is_err());
        for (field, value) in [
            ("chatId", json!("oc_group")),
            ("policyId", json!("policy-1")),
            ("policyVersion", json!(2)),
            ("timeoutMs", json!(1000)),
            ("images", json!([{"messageId":"om_1","jpeg":"jpeg"}])),
            (
                "tools",
                json!([{"name":"memory_search","description":"非法工具","parameters":{"type":"object"}}]),
            ),
        ] {
            let mut payload = serde_json::to_value(&r).unwrap();
            payload[field] = value;
            let altered: ModelRequest = serde_json::from_value(payload).unwrap();
            assert!(!altered.is_memory_organization(), "{field}");
            assert!(altered.validate().is_err(), "{field}");
            assert!(!gate.claim(&s, &altered), "{field}");
        }
        assert!(gate.claim(&s, &r));
        assert!(gate.allowed(&s, &r));
        assert!(!gate.allowed(&pending, &r));
        gate.finish(&r.call_id, true);
        assert!(!gate.claim(&s, &r));
        let mut next = s.clone();
        let mut request = r.clone();
        request.call_id = uuid::Uuid::new_v4().to_string();
        next["agent"]["organizationRequest"]["batchIndex"] = json!(1);
        next["agent"]["organizationRequest"]["callId"] = json!(request.call_id);
        assert!(!gate.claim(&next, &request));
        next["agent"]["organizationRequest"]["memoryIds"] = json!(["a", "c"]);
        request.messages[1].content = Some(
            request.messages[1]
                .content
                .as_ref()
                .unwrap()
                .replace("记忆 b", "记忆 c"),
        );
        assert!(gate.claim(&next, &request));
        gate.finish(&request.call_id, true);
        assert!(!gate.claim(&s, &r));
    }

    #[test]
    fn only_explicit_global_knowledge_can_be_organized_across_chats() {
        let (_, _, _, mut s, r) = fixture(true);
        let mut gate = Gate::default();
        for i in 0..2 {
            s["agent"]["memories"][i]["scope"] = json!("global");
        }
        s["agent"]["memories"][1]["chatId"] = json!("oc_second");
        s["agent"]["memories"][1]["allowedChatIds"] = json!([]);
        assert!(!gate.claim(&s, &r));
        s["agent"]["memories"][0]["globalKnowledgeApproved"] = json!(true);
        assert!(!gate.claim(&s, &r));
        s["agent"]["memories"][1]["globalKnowledgeApproved"] = json!(true);
        assert!(gate.claim(&s, &r));
        assert!(gate.allowed(&s, &r));
        s["agent"]["memories"][1]["scope"] = json!("chat");
        assert!(!gate.allowed(&s, &r));
    }

    #[test]
    fn native_gate_reconstructs_the_batch_category_and_denies_relabelled_or_mixed_rows() {
        let (_, _, _, mut s, r) = fixture(true);
        let mut gate = Gate::default();
        let mut altered = r.clone();
        let mut body: Value =
            serde_json::from_str(r.messages[1].content.as_deref().unwrap()).unwrap();
        altered.messages[1].content = Some(json!({"memories":body["memories"]}).to_string());
        assert!(!gate.claim(&s, &altered));
        body["category"] = json!("preference");
        altered.messages[1].content = Some(body.to_string());
        assert!(!gate.claim(&s, &altered));
        s["agent"]["memories"][0]["category"] = json!("preference");
        s["agent"]["memories"][0]["kind"] = json!("owner_preference");
        assert!(!gate.claim(&s, &r));
        assert!(!gate.claim(&s, &altered));
        s["agent"]["memories"][1]["category"] = json!("preference");
        s["agent"]["memories"][1]["kind"] = json!("owner_preference");
        assert!(!gate.claim(&s, &r));
        assert!(gate.claim(&s, &altered));
        assert!(gate.allowed(&s, &altered));
        assert!(!gate.allowed(&s, &r));
    }

    #[test]
    fn weekly_route_requires_fresh_consent_and_only_consumes_a_single_slot() {
        let (_, _, _, s, r) = fixture(true);
        let mut gate = Gate::default();
        for (field, bad) in [
            ("/agent/enabled", json!(false)),
            ("/agent/learning/enabled", json!(false)),
            ("/agent/learning/weekly", json!(false)),
            ("/agent/learning/generation", Value::Null),
            ("/agent/learning/organizationModel", Value::Null),
            ("/agent/learning/modelFingerprint", json!("c".repeat(64))),
            ("/agent/organizationRequest/weeklySlot", json!(1)),
            ("/agent/learning/since", json!(now_ms() + 60_000)),
        ] {
            let mut changed = s.clone();
            *changed.pointer_mut(field).unwrap() = bad;
            assert!(!gate.claim(&changed, &r), "{field}");
        }
        assert!(gate.claim(&s, &r));
        assert!(gate.allowed(&s, &r));
        gate.finish(&r.call_id, false);
        assert!(!gate.claim(&s, &r));
    }

    #[test]
    fn missing_tail_members_can_be_joined_without_overwriting_the_visible_page() {
        let (_, _, _, mut s, r) = fixture(true);
        let mut rows = s["agent"]["memories"].as_array().unwrap().clone();
        let b = rows.remove(1);
        while rows.len() < 100 {
            let mut extra = rows[1].clone();
            extra["memoryId"] = json!(format!("row{}", rows.len()));
            rows.push(extra);
        }
        s["agent"]["memories"] = json!(rows);
        s["data"]["memoryCount"] = json!(101);
        let mut gate = Gate::default();
        assert!(!gate.claim(&s, &r));
        s["agent"]["organizationRequest"]["extra"] = json!([rows[0]]);
        assert!(!gate.claim(&s, &r));
        s["agent"]["organizationRequest"]["extra"] = json!([b]);
        assert!(gate.claim(&s, &r));
    }
}
