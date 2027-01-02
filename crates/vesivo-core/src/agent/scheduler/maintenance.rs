//! Explicit erasure and configuration reset. Stop the runner before changing any ledger.
use super::*;

impl Service {
    pub(crate) fn agent_delete_bodies(&mut self) -> Result<()> {
        self.agent.local_change = None;
        self.agent_stop();
        self.agent_tx(|| {
            self.focus_clear(true)?;
            self.clear_delegation_discovery()?;
            self.db.execute("DELETE FROM agent_settings WHERE key GLOB 'taskBatch:*'",[])?;
            for mut t in self.a_rows("SELECT task_json FROM agent_tasks", [])? {
                self.count_missing(&mut t, "task")?;
                remove(
                    &mut t,
                    &[
                        "review",
                        "delegation","delegationState","delegationDelivery","delegationAnalysis",
                        "ownerReactions",
                        "reactionResolved",
                        "focusDraft",
                        "imageSources",
                        "imageFollowUps",
                        "cloudGeneration","cloudSources","cloudDocuments",
                        "incoming",
                        "humanHandling",
                        "humanAssistance",
                        "humanAccepted",
                        "humanFollowUps",
                        "humanReplied",
                        "ownerNote",
                        "openQuestion",
                        "requiresOwnerFact",
                        "ownerQuestion",
                        "priorOwnerAnswers",
                        "rewrite",
                        "question",
                        "questionKind",
                        "suggestions",
                        "noReplyOption",
                        "decisionAnswerVersion",
                        "factAnswerVersion",
                        "lastProgress",
                        "note",
                        "participation",
                        "beforeProgress",
                        "participationStopped",
                        "extractionGeneration",
                        "extractionObject",
                        "extractionThread",
                        "topic",
                        "verb",
                        "dueDay",
                    ],
                );
                let steps = items(&t["steps"])
                    .iter()
                    .map(|s| {
                        selected(
                            s,
                            &["stepId", "name", "status", "startedAtMs", "completedAtMs"],
                        )
                    })
                    .collect::<Vec<_>>();
                if !final_state(&t) {
                    t["status"] = json!(if self.uncertain(s(&t["taskId"]))? {
                        "unknown"
                    } else {
                        "cancelled"
                    })
                }
                extend(
                    &mut t,
                    json!({"instruction":"","title":"正文已删除","completionCriteria":"","bodyDeleted":true,"pendingCalls":[],"documentEvidence":{},"steps":steps,"result":null,"reason":"本机正文已删除；外部已发送内容无法由此撤回。"}),
                );
                inc(&mut t, "informationVersion", 1);
                self.save_task(&t)?;
            }
            for mut p in self.a_rows("SELECT policy_json FROM agent_policies", [])? {
                self.count_missing(&mut p, "policy")?;
                self.save_policy(&p)?
            }
            let notes=self.a_rows(
                "SELECT memory_json FROM agent_memories WHERE deleted=0
                 UNION ALL SELECT memory_json FROM agent_memory_proposals",
                [],
            )?;
            for note in notes {
                if note["source"]["type"] == "merged" {
                    self.forget_memory_origins(s(&note["accountKey"]), &note)?;
                }
                self.forget_memory_content(s(&note["accountKey"]), &note)?;
            }
            self.db.execute_batch(
                "DELETE FROM agent_samples;
                 DELETE FROM agent_settings WHERE key LIKE 'organization:%';
                 DELETE FROM agent_memory_proposals;
                 DELETE FROM agent_contexts;
                 UPDATE agent_memories SET memory_json='{}',deleted=1;
                 UPDATE agent_approvals SET approval_json=json_set(
                   json_remove(approval_json,'$.draft','$.incoming','$.sourceVersion','$.previousDraft','$.rewriteFailed'),'$.arguments',json('{}'),'$.status','expired');
                 UPDATE agent_operations SET arguments_json='{}',result_json=NULL;
                 UPDATE agent_calls SET usage_json=NULL;"
            )?;
            self.memory_version.replace(self.id());
            self.proposal_version.replace(self.id());
            Ok(())
        })?;
        self.changed()
    }
    pub(crate) fn agent_clear(&mut self, erase: bool) -> Result<()> {
        self.agent.local_change = None;
        self.agent_stop();
        self.agent_tx(|| {
            self.focus_clear(erase)?;
            self.clear_delegation_discovery()?;
            self.aset("enabled", &json!(false))?;
            self.db.execute_batch("DELETE FROM agent_samples; DELETE FROM agent_settings WHERE key LIKE 'defaultPolicy:%' OR key LIKE 'replySettings:%' OR key LIKE 'cloudReading:%' OR key LIKE 'taskExtraction:%' OR key LIKE 'taskBatch:%' OR key LIKE 'learning:%'")?;
            for mut p in self.a_rows("SELECT policy_json FROM agent_policies", [])? {
                extend(&mut p, json!({"enabled":false,"revoked":true}));
                inc(&mut p, "version", 1);
                self.save_policy(&p)?;
            }
            if erase {
                self.db.execute_batch(
                    "DELETE FROM agent_contexts;
                     DELETE FROM agent_calls;
                     DELETE FROM agent_operations;
                     DELETE FROM agent_events;
                     DELETE FROM agent_tasks;
                     DELETE FROM agent_memories;
                     DELETE FROM agent_memory_proposals;
                     DELETE FROM agent_memory_tombstones;
                     DELETE FROM agent_memory_source_tombstones;
                     DELETE FROM agent_approvals;
                     DELETE FROM agent_policies;
                     DELETE FROM agent_settings;"
                )?;
                self.memory_version.replace(self.id());
                self.proposal_version.replace(self.id());
            }
            Ok(())
        })?;
        self.changed()
    }
}
