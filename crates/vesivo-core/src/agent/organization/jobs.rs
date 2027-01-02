//! Manual and weekly organization share the same plan and execution path.
//! No partial batch, prompt, or raw response is saved as an approved memory.
use super::*;
use model::{Plan, decode};

const CHANGED: &str = "记忆或学习设置已变化，请重新整理。";

pub(super) struct Run {
    id: String,
    account: String,
    session: V,
    version: String,
    fingerprint: V,
    generation: V,
    weekly: Option<i64>,
    plan: Plan,
    batch: usize,
    previous: String,
    result: Queue,
    trace: Trace,
}

impl Run {
    fn current(&self, service: &Service) -> Result<()> {
        let cfg = service.learning_config(&self.account)?;
        check(
            !service.cancelled()
                && !service.paused
                && !service.sleeping
                && !service.maintenance
                && service.verified_connection()
                && service.active_key()? == self.account
                && service.connection["sessionId"] == self.session
                && *service.memory_version.borrow() == self.version
                && model_ready(&service.model)
                && service.model["fingerprint"] == self.fingerprint
                && cfg["generation"] == self.generation
                && digest(&json!(Queue::load(service, &self.account)?)) == self.previous,
            "conflict",
            CHANGED,
        )?;
        if let Some(slot) = self.weekly {
            check(
                yes(&service.aget("enabled", json!(false))?)
                    && yes(&cfg["enabled"])
                    && yes(&cfg["weekly"])
                    && cfg["modelFingerprint"] == self.fingerprint
                    && cfg["organizationModel"] == self.fingerprint
                    && slot >= n(&cfg["since"])
                    && memory_organization_weekly_slot(
                        service.now(),
                        n(&cfg["weeklyHour"]) as u32,
                        n(&cfg["weekDay"]) as u32,
                    ) == Some(slot),
                "conflict",
                CHANGED,
            )?;
        }
        Ok(())
    }

    fn publish(&mut self, service: &Service) -> Result<usize> {
        self.current(service)?;
        let saved = service.memories(&self.account)?;
        let rows = index(&saved, &self.account, service.now());
        check(
            self.result
                .groups
                .iter()
                .all(|g| g.current(&rows).is_some()),
            "conflict",
            CHANGED,
        )?;
        self.result.kept.retain(|g| g.current(&rows).is_some());
        self.result.groups.sort_by_key(|g| {
            (
                g.kind as u8,
                std::cmp::Reverse(n(&rows[g.memory_ids[0].as_str()]["updatedAtMs"])),
            )
        });
        self.trace.step(Stage::Commit, service.now());
        service.atomic(|| {
            if digest(&json!(self.result)) != self.previous {
                self.result.save(service, &self.account)?;
            }
            if let Some(week) = self.weekly {
                service.aset(
                    &format!("maintenance:{}", self.account),
                    &json!({"weekly":week}),
                )?;
            }
            Ok(())
        })?;
        Ok(self.result.groups.len())
    }

    fn batch(&mut self, service: &mut Service) -> Result<()> {
        self.current(service)?;
        let ids = self.plan.next().ok_or_else(|| safe_error("protocol"))?;
        let saved = service.memories(&self.account)?;
        let body = memory_organization_input(&self.account, &saved, &ids, service.now())
            .ok_or_else(|| Error::new("conflict", CHANGED))?;
        let extras = saved
            .iter()
            .skip(100)
            .filter(|m| ids.contains(&m["memoryId"]))
            .collect::<Vec<_>>();
        let call = service.id();
        let base = json!({"callId":call,"taskId":self.id,"accountKey":self.account,"chatId":"memory",
            "policyId":"memory.organize","policyVersion":1,"modelFingerprint":self.fingerprint});
        let request = merged(
            base.clone(),
            &json!({"messages":[
            {"role":"system","content":MEMORY_ORGANIZATION_PROMPT},{"role":"user","content":body}
        ],"tools":[],"timeoutMs":MODEL_TIMEOUT_MS}),
        );
        // Reserve the automatic slot before the first external call. Even an
        // interrupted run must not generate a billable retry on each tick.
        service.agent_tx(|| {
            if self.batch == 0
                && let Some(slot) = self.weekly
            {
                let key = format!("maintenance:{}", self.account);
                let mut mark = service.aget(&key, json!({}))?;
                mark["weeklyAttempt"] = json!(slot);
                service.aset(&key, &mark)?;
            }
            service.register_model_call(&base)
        })?;
        self.trace.step(Stage::Model, service.now());
        service.agent.organization.status["currentBatch"] = json!(self.batch + 1);
        service.agent.organization.request = json!({"runId":self.id,"callId":call,"manual":self.weekly.is_none(),
            "weeklySlot":self.weekly,"accountKey":self.account,"sessionId":self.session,
            "memoryVersion":self.version,"modelFingerprint":self.fingerprint,"generation":self.generation,
            "batchIndex":self.batch,"batchCount":self.plan.count,"memoryIds":ids,"extra":extras});
        let announced = service.progress();
        service.agent.organization.request = V::Null;
        announced?;
        let msg = service.run_registered_model(None, base, request)?;
        self.current(service)?;
        self.trace.step(Stage::Validate, service.now());
        check(
            msg.get("toolCalls")
                .is_none_or(|calls| calls.as_array().is_some_and(Vec::is_empty))
                && msg["toolCallId"].is_null(),
            "protocol",
            "整理结果不能包含工具调用。",
        )?;
        let current = service.memories(&self.account)?;
        let rows = index(&current, &self.account, service.now());
        let still_valid = ids.iter().all(|id| {
            rows.get(s(id))
                .is_some_and(|m| saved.iter().any(|row| row == *m))
        });
        check(still_valid, "conflict", CHANGED)?;
        for group in decode(s(&msg["content"]), &ids, &rows)? {
            // Overlapping block comparisons can return the same source twice.
            // Keep decisions disjoint and never revive a "keep both" receipt.
            if !self
                .result
                .kept
                .iter()
                .any(|g| g.memory_ids.iter().all(|id| group.memory_ids.contains(id)))
                && !self
                    .result
                    .groups
                    .iter()
                    .any(|g| g.memory_ids.iter().any(|id| group.memory_ids.contains(id)))
            {
                self.result.groups.push(group);
            }
        }
        self.batch += 1;
        Ok(())
    }
}

impl Service {
    pub(in crate::agent) fn start_manual_organization(
        &mut self,
        account: &str,
        p: &V,
    ) -> Result<V> {
        check(
            !self.agent.organization.running(),
            "conflict",
            "正在整理记忆。",
        )?;
        check(
            self.agent.manual_batches.is_empty(),
            "conflict",
            "正在总结，请稍后再整理。",
        )?;
        allow(
            !self.paused && !self.sleeping && !self.cancelled() && model_ready(&self.model),
            "请先恢复运行并核对学习模型。",
        )?;
        check(
            p["modelFingerprint"] == self.model["fingerprint"],
            "conflict",
            "学习模型已变化，请重新核对。",
        )?;
        check(
            p["memoryVersion"] == *self.memory_version.borrow(),
            "conflict",
            "记忆已更新，请重新核对。",
        )?;
        let cfg = self.learning_config(account)?;
        self.start_organization(account, &cfg, None)?;
        Ok(self.agent.organization.status.clone())
    }

    pub(crate) fn start_weekly_organization(
        &mut self,
        account: &str,
        cfg: &V,
        slot: i64,
    ) -> Result<()> {
        let mark = self.aget(&format!("maintenance:{account}"), V::Null)?;
        if self.agent.organization.running()
            || slot < n(&cfg["since"])
            || slot <= n(&mark["weekly"]).max(n(&mark["weeklyAttempt"]))
            || !yes(&self.aget("enabled", json!(false))?)
            || !model_ready(&self.model)
            || cfg["organizationModel"] != self.model["fingerprint"]
        {
            return Ok(());
        }
        self.start_organization(account, cfg, Some(slot))
    }

    fn start_organization(&mut self, account: &str, cfg: &V, weekly: Option<i64>) -> Result<()> {
        let memories = self.memories(account)?;
        let mut rows = index(&memories, account, self.now());
        let mut old = Queue::load(self, account)?;
        let previous = digest(&json!(old));
        old.kept.retain(|g| g.current(&rows).is_some());
        old.groups
            .retain(|g| g.learning_update && g.current(&rows).is_some());
        for group in &old.groups {
            for id in &group.memory_ids {
                rows.remove(id.as_str());
            }
        }
        let plan = Plan::new(&memories, &rows, &old.kept);
        let mut run = Run {
            id: self.id(),
            account: account.to_owned(),
            session: self.connection["sessionId"].clone(),
            version: self.memory_version.borrow().clone(),
            fingerprint: self.model["fingerprint"].clone(),
            generation: cfg["generation"].clone(),
            weekly,
            plan,
            batch: 0,
            previous,
            result: old,
            trace: Trace::new(Operation::OrganizeMemory, Stage::Scope, self.now()),
        };
        run.current(self)?;
        let mut status = json!({"runId":run.id,"manual":weekly.is_none(),"running":run.plan.count>0,"batchCount":run.plan.count});
        if run.plan.count == 0 {
            status["groups"] = json!(run.publish(self)?);
        } else {
            self.agent.organization.run = Some(run);
        }
        self.agent.organization.status = status;
        if let Err(error) = self.changed() {
            self.agent.organization = Default::default();
            return Err(error);
        }
        Ok(())
    }

    pub(in crate::agent) fn run_organization_batch(&mut self) -> Result<()> {
        let Some(mut run) = self.agent.organization.run.take() else {
            return Ok(());
        };
        let result = run.batch(self);
        if result.is_ok() && run.batch < run.plan.count {
            self.agent.organization.run = Some(run);
            return Ok(());
        }
        let result = result.and_then(|()| run.publish(self));
        let status = &mut self.agent.organization.status;
        status["running"] = json!(false);
        let code = match result {
            Ok(groups) => {
                status["groups"] = json!(groups);
                Code::Ok
            }
            Err(e) => {
                status["error"] = json!(match e.kind.as_str() {
                    "conflict" => CHANGED,
                    "protocol" => "模型返回的整理建议无效，请重新整理。",
                    "auth" | "permission" => "未能完成整理，请核对学习模型与授权。",
                    "storage" => "未能保存整理建议，请稍后重试。",
                    _ => "学习模型未能完成整理，请稍后重试。",
                });
                Code::error(&e.kind)
            }
        };
        self.diagnostic_end(run.trace, code);
        Ok(())
    }
}
