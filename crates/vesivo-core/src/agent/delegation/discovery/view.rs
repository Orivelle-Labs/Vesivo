use super::*;
use std::collections::HashSet;

const FOLLOW: &str =
    "跟进这条消息中的事项，先核实最新进展。如有延期，问清尚未说明的原因和新的预计时间。";

impl Service {
    pub(super) fn delegation_already_tracks(&self, account: &str, message: &V) -> Result<bool> {
        Ok(self.db.exists(
            "SELECT 1 FROM agent_tasks t WHERE account_key=? AND chat_id=?
             AND business_key GLOB 'delegate:*' AND status NOT IN ('cancelled','failed')
             AND json_extract(task_json,'$.threadId') IS ?
             AND EXISTS(SELECT 1 FROM json_each(t.task_json,'$.source.messageIds')
                        WHERE value=? OR value=?)",
            params![
                account,
                s(&message["chatId"]),
                topic::id(message),
                s(&message["messageId"]),
                message["parentId"].as_str()
            ],
        )?)
    }

    pub(in crate::agent) fn delegation_suggestions(&self, account: &str) -> Result<Vec<V>> {
        if !ready(self, account)? {
            return Ok(Vec::new());
        }
        let state = self.discovery_state(account)?;
        let cutoff = self.now() - AGE;
        // Reuse the existing model decisions. Never put a focus summary or a
        // private local task in the queue for a second analysis.
        let focus = self.a_rows(
            "SELECT data FROM focus_items WHERE account=? AND at>=?
             AND json_extract(data,'$.status')='open'
             AND json_extract(data,'$.level') IN ('important','urgent')
             AND json_extract(data,'$.ignored')=0 AND coalesce(json_extract(data,'$.deleted'),0)=0
             ORDER BY at DESC LIMIT 24",
            params![account, cutoff],
        )?;
        let linked = self.a_rows(
            "SELECT task_json FROM agent_tasks WHERE account_key=? AND business_key GLOB 'local:*'
             AND status='waiting_information' AND json_extract(task_json,'$.updatedAtMs')>=?
             AND json_extract(task_json,'$.localOnly')=1
             AND coalesce(json_extract(task_json,'$.bodyDeleted'),0)=0
             AND json_array_length(task_json,'$.source.messageIds')>1
             ORDER BY json_extract(task_json,'$.updatedAtMs') DESC LIMIT 24",
            params![account, cutoff],
        )?;
        let visible = items(&state["visible"]);
        if focus.is_empty() && linked.is_empty() && visible.is_empty() {
            return Ok(Vec::new());
        }
        let owner = self.binding()?["userOpenId"].clone();
        let cfg = self.task_extraction(account)?;
        let rule = self.reply_settings(account)?;
        let scopes = scopes(self, account)?;
        let mut refs = HashMap::<&str, HashSet<&str>>::new();
        for row in focus.iter().chain(&linked).chain(visible) {
            let chat = s(&row["chatId"]);
            if !scopes.contains_key(chat) {
                continue;
            }
            let entry = refs.entry(chat).or_default();
            for mid in items(&row["sources"])
                .iter()
                .chain(items(&row["source"]["messageIds"]))
                .chain([&row["messageId"]])
                .filter(|mid| stable_id(mid))
            {
                entry.insert(s(mid));
            }
        }
        let mut known = HashMap::new();
        for (chat, ids) in refs {
            let scope = &scopes[chat];
            for m in self.list_messages(chat, Some(&json!(ids)))? {
                if scope.readable(&m, self.now()) && !handed_off(&scope.policy) {
                    known.insert((chat, s(&m["messageId"]).to_owned()), m);
                }
            }
        }
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        for row in focus.iter().chain(&linked).chain(visible) {
            let chat = s(&row["chatId"]);
            let Some(scope) = scopes.get(chat) else {
                continue;
            };
            let mid = if row["sources"].is_array() {
                row["sources"]
                    .as_array()
                    .and_then(|x| x.last())
                    .unwrap_or(&V::Null)
            } else if row["localOnly"] == true {
                latest(row)
            } else {
                &row["messageId"]
            };
            let Some(m) = known.get(&(chat, s(mid).to_owned())) else {
                continue;
            };
            let id = identifier(account, &row["chatId"], mid);
            if has(&state["dismissed"], &id)
                || m["source"] != "peer"
                || m["sender"]["id"] == owner
                || !topic::same(row, m)
                || n(&m["createTimeMs"]) < cutoff
                || self.delegation_already_tracks(account, m)?
            {
                continue;
            }
            let (title, reason, instruction) = if row["sources"].is_array() {
                let watch = self.focus_rule(account, chat)?;
                if watch["ruleId"] != row["ruleId"]
                    || self.focus_check(&watch).is_err()
                    || !items(&row["sources"]).iter().all(|id| {
                        known.get(&(chat, s(id).to_owned())).is_some_and(|other| {
                            other["source"] == "peer"
                                && topic::same(row, other)
                                && n(&other["createTimeMs"]) > n(&watch["since"])
                        })
                    })
                {
                    continue;
                }
                (
                    excerpt(s(&row["title"]), 72),
                    excerpt(s(&row["reason"]), 128),
                    FOLLOW,
                )
            } else if row["localOnly"] == true {
                if cfg.is_null()
                    || row["extractionGeneration"] != cfg["generation"]
                    || !allowed(&scope.policy, &cfg, m)
                    || !signal(m)
                    || !has(&row["source"]["messageIds"], &m["parentId"])
                    || !known
                        .get(&(chat, s(&m["parentId"]).to_owned()))
                        .is_some_and(|parent| {
                            topic::same(parent, m) && parent["sender"]["id"] == owner
                        })
                {
                    continue;
                }
                (
                    excerpt(s(&row["title"]), 72),
                    "对方回复了这条待办，后续安排可能有变。".into(),
                    FOLLOW,
                )
            } else {
                if row["suggestionId"] != id
                    || !current(scope, &cfg, &rule, &owner, row, m, self.now())
                {
                    continue;
                }
                let range = n(&row["start"]) as usize..n(&row["end"]) as usize;
                let Some(word) = s(&m["text"]).get(range).filter(|x| !x.is_empty()) else {
                    continue;
                };
                match s(&row["kind"]) {
                    "delay" => (
                        format!("跟进{word}"),
                        "来信提到延期或阻塞，可以核实影响和新的预计时间。".into(),
                        FOLLOW,
                    ),
                    "coordinate" => (
                        format!("协调{word}"),
                        "这件事可能需要其他人配合。".into(),
                        "先向原会话核实具体阻塞和需要的协助。联系新对象前，先让我确认收件人和可以透露的内容。",
                    ),
                    "waiting" => (
                        format!("跟进{word}"),
                        "对方提到稍后反馈，可以先等到约定时间。".into(),
                        "先观察这条消息约定的进展，到约定时间再检查。若仍无明确反馈，再拟一条简短询问。",
                    ),
                    _ => continue,
                }
            };
            if seen.insert(id.clone()) {
                result.push(
                    json!({"suggestionId":id,"chatId":chat,"messageId":mid,"title":title,
                    "reason":reason,"instruction":instruction,"atMs":m["createTimeMs"]}),
                );
            }
        }
        result.sort_by_key(|x| std::cmp::Reverse(n(&x["atMs"])));
        result.truncate(MAX_ROWS);
        Ok(result)
    }
}
