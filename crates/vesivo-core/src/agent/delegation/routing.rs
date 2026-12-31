//! Claim an incoming event once, before generic inbox drafting. Quoted
//! platform receipts outrank topic matches, then named deliverables. A tie
//! remains a clue and never becomes an automatic reply or proof of delivery.
use super::*;

fn relevance(t: &V, c: &V, m: &V, group: bool) -> u8 {
    if n(&m["createTimeMs"]) <= n(&c["since"]) || !topic::same(c, m) || c["chatId"] != m["chatId"] {
        return 0;
    }
    let history = items(&t["delegationState"]["history"]);
    if stable_id(&m["parentId"]) {
        return if m["parentId"] == c["messageId"]
            || m["parentId"] == c["sentId"]
            || history.iter().any(|e| {
                e["chatId"] == m["chatId"] && topic::same(e, m) && e["messageId"] == m["parentId"]
            }) {
            5
        } else {
            0
        };
    }
    if inbox_queue::starts_new_topic(m) {
        return 0;
    }
    let object = format!("{} {}", s(&t["title"]), s(&t["instruction"])).to_lowercase();
    let value = s(&m["text"]).to_lowercase();
    let subject = terms(&object);
    let matches = terms(&value)
        .into_iter()
        .filter(|w| {
            subject.contains(w)
                && !matches!(
                    *w,
                    "跟进"
                        | "目前"
                        | "帮我"
                        | "时间"
                        | "安排"
                        | "一下"
                        | "确认"
                        | "请问"
                        | "现在"
                        | "完成"
                        | "进度"
                        | "是否"
                        | "可以"
                        | "预计"
                        | "明天"
                        | "今天"
                        | "情况"
                        | "项目"
                        | "延期"
                )
        })
        .count();
    if matches > 0 {
        return if matches > 1 || topic::valid(&c["threadId"]) {
            4
        } else {
            3
        };
    }
    if topic::valid(&c["threadId"]) {
        return 2;
    }
    let recent = n(&m["createTimeMs"]) - n(&c["sentAt"]).max(n(&c["since"])) <= 3 * DAY;
    let familiar = history.iter().any(|e| {
        e["chatId"] == m["chatId"]
            && e["kind"] == "peer"
            && e["sender"] == m["sender"]["id"]
            && stable_id(&e["sender"])
    });
    static UPDATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)延期|推迟|要晚|赶不|来不及|没法|暂时|排期|卡在|阻塞|交付|还差|已发|完成|提测|验收|通过|批准|同意|没问题|收到|预计|本周|周[一二三四五六日]|进度|明天|今天|还没|已恢复|已解决|^(?:好的?|行|可以|没问题|ok)[！。! ]*$|delay|blocked|approved|done|deliver|ready|[0-9]%").unwrap()
    });
    if recent && UPDATE.is_match(&value) && (!group || familiar) {
        2
    } else if recent && UPDATE.is_match(&value) {
        1
    } else {
        0
    }
}

impl Service {
    fn active_delegations(&self, account: &str) -> Result<Vec<V>> {
        self.a_rows("SELECT task_json FROM agent_tasks WHERE account_key=? AND business_key GLOB 'delegate:*'
            AND status NOT IN ('completed','cancelled') AND json_type(task_json,'$.delegation')='object'",[account])
    }

    pub(in crate::agent) fn route_delegation(
        &self,
        p: &V,
        m: &V,
        group: bool,
    ) -> Result<(Option<String>, bool)> {
        let mut hits = Vec::new();
        let mut best = 0;
        let recipient = if group {
            V::Null
        } else {
            evidence::recipient_stamp(s(&p["accountKey"]), s(&p["chatId"]), s(&m["sender"]["id"]))
        };
        let same_person = |c: &V| c.get("recipient") == Some(&recipient);
        for t in self.active_delegations(s(&p["accountKey"]))? {
            let mut uncertain_contact = V::Null;
            if t["status"] == "unknown"
                && t["chatId"] == p["chatId"]
                && topic::same(&t, m)
                && same_person(&t["delegationState"])
                && t["delegationState"]["target"] == binding(p)
            {
                // A reply can precede readback of the first or expanded send.
                // Hold only source references. It grants no permission to send.
                uncertain_contact = selected(&t, &["chatId", "threadId"]);
                uncertain_contact["since"] = t["delegationDelivery"]["preparedAtMs"].clone();
                uncertain_contact["sentId"] = self.delegation_platform_id(&t)?.unwrap_or_default();
            }
            let c = items(&t["delegationState"]["contacts"]).iter().find(|c| {
                c["chatId"] == p["chatId"]
                    && topic::same(c, m)
                    && same_person(c)
                    && c["binding"] == binding(p)
            });
            let score =
                c.map_or(0, |c| relevance(&t, c, m, group))
                    .max(if uncertain_contact.is_null() {
                        0
                    } else {
                        relevance(&t, &uncertain_contact, m, group)
                    });
            if t["status"] == "paused" && score < 3 {
                continue;
            }
            if score == 0 || score < best {
                continue;
            }
            if score > best {
                hits.clear();
                best = score;
            }
            hits.push(t);
        }
        if hits.is_empty() {
            return Ok((None, false));
        }
        let ambiguous = hits.len() != 1 || best == 1;
        let mut claimed = None;
        let mut review = ambiguous;
        for mut t in hits {
            let id = s(&t["taskId"]).to_owned();
            let uncertain = t["status"] == "unknown" || self.uncertain(&id)?;
            let mut e = evidence::reference(m);
            if ambiguous {
                e["kind"] = json!("clue");
                // Do not make a weak match the parent of a later reply.
                let clues = &mut t["delegationState"]["clues"];
                if !clues.is_array() {
                    *clues = json!([]);
                }
                if let Some(rows) = clues.as_array_mut() {
                    rows.push(e);
                    if rows.len() > 4 {
                        rows.remove(0);
                    }
                }
                if t["delegation"]["stage"] == "waiting" {
                    t["reason"] = json!("有可能相关的新消息，尚未用作进度依据。");
                }
            } else {
                e["match"] = json!(best);
                let pending = &mut t["delegationState"]["pending"];
                if !items(pending)
                    .iter()
                    .any(|row| row["messageId"] == e["messageId"])
                {
                    if items(pending).len() >= 12 && uncertain {
                        t["delegationState"]["overflow"] = json!(true);
                    } else if items(pending).len() >= 12 {
                        self.pause_delegation(
                            &mut t,
                            "待核对的进展较多，请先查看原会话。",
                            "overflow",
                        )?;
                    } else {
                        push(pending, e)?;
                    }
                }
                if !uncertain
                    && !one_of(
                        &t["delegation"]["stage"],
                        &["paused", "manual", "decision", "failed"],
                    )
                {
                    if t["delegation"]["stage"] != "waiting" {
                        self.retire_delegation_send(&mut t)?;
                        t["delegationState"]["reviewOnly"] = json!(true);
                    }
                    waiting(&mut t, "收到相关消息，正在核对进展。");
                    t["delegationState"]["checkAt"] = json!(self.now() + 2000);
                }
            }
            bump(&mut t, self.now());
            self.save_task(&t)?;
            if t["delegation"]["kind"] == "notify" {
                // While awaiting readback, still leave a question in the
                // ordinary inbox. The notification cannot own the reply.
                review = true;
            } else if !ambiguous {
                claimed = Some(id);
            }
        }
        // A directed question that only weakly matches a task still belongs
        // in the conversation inbox. Keep it out of automatic sending.
        Ok((claimed, review))
    }

    pub(in crate::agent) fn delegation_takeover(&self, p: &V, m: Option<&V>) -> Result<()> {
        for mut t in self.active_delegations(s(&p["accountKey"]))? {
            let touches = |c: &V| c["chatId"] == p["chatId"] && m.is_none_or(|m| topic::same(c, m));
            if (!touches(&t) && !items(&t["delegationState"]["contacts"]).iter().any(touches))
                || m.is_some_and(|m| n(&m["createTimeMs"]) < n(&t["createdAtMs"]))
                || one_of(&t["status"], &["unknown", "paused"])
                || self.uncertain(s(&t["taskId"]))?
            {
                continue;
            }
            self.retire_delegation_send(&mut t)?;
            t["delegationState"]["reviewOnly"] = json!(true);
            if items(&t["delegationState"]["contacts"]).is_empty() {
                remove(&mut t["delegationState"], &["confirmedAt"]);
                self.pause_delegation(&mut t, "你已介入，原计划需重新核对。", "takeover")?;
            } else if !one_of(&t["delegation"]["stage"], &["manual", "decision"]) {
                origin(&mut t)?;
                waiting(&mut t, "你已介入，继续观察进展，后续草稿将先交你核对。");
                t["dueAtMs"] = json!(n(&t["dueAtMs"]).max(self.now() + HOUR));
            }
            bump(&mut t, self.now());
            self.save_task(&t)?;
        }
        Ok(())
    }

    pub(in crate::agent) fn delegation_policy_changed(
        &self,
        account: &str,
        chat: &str,
    ) -> Result<()> {
        for mut t in self.active_delegations(account)? {
            if !one_of(&t["status"], &["unknown", "paused"])
                && (t["chatId"] == chat
                    || items(&t["delegationState"]["contacts"])
                        .iter()
                        .any(|c| c["chatId"] == chat))
                && !self.uncertain(s(&t["taskId"]))?
            {
                self.pause_delegation(&mut t, "会话授权已变化，请重新核对。", "permission")?;
                bump(&mut t, self.now());
                self.save_task(&t)?;
            }
        }
        Ok(())
    }
}
