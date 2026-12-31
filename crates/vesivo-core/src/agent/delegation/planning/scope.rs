use super::*;

/// A name in the local directory is not a grant. All delegation reads,
/// including discovery previews, start from this intersection.
pub(in crate::agent::delegation) struct Scope {
    pub chat: V,
    pub policy: V,
    since: i64,
}

pub(in crate::agent::delegation) fn marker(policy: &V) -> V {
    selected(
        policy,
        &[
            "policyId",
            "version",
            "accountKey",
            "chatId",
            "chatRevision",
            "readGrantId",
            "modelFingerprint",
            "activatedAtMs",
        ],
    )
}

impl Scope {
    pub fn readable(&self, m: &V, now: i64) -> bool {
        let at = n(&m["createTimeMs"]);
        m["chatId"] == self.chat["chatId"]
            && stable_id(&m["messageId"])
            && stable_id(&m["sender"]["id"])
            && m["sender"]["type"] == "user"
            && (self.since.max(1)..=now).contains(&at)
            && m["firstSeenMs"].as_i64().unwrap_or(at) >= n(&self.policy["activatedAtMs"])
            && (m["deleted"].is_null() || m["deleted"] == false)
            && (m["bodyDeleted"].is_null() || m["bodyDeleted"] == false)
            && !yes(&m["baseline"])
            && !yes(&m["mentionAwaitingHistory"])
            && if m["threadId"].is_null() {
                !topic::required(&self.chat)
            } else {
                self.chat["chatType"] == "group" && topic::valid(&m["threadId"])
            }
    }
}

pub(in crate::agent::delegation) fn ready(v: &Service, account: &str) -> Result<bool> {
    Ok(!account.is_empty()
        && v.verified_connection()
        && account == v.active_key()?
        && !v.paused
        && !v.sleeping
        && !v.stopping
        && !v.maintenance
        && !v.agent.stopped
        && !v.cancelled()
        && yes(&v.aget("enabled", json!(false))?)
        && model_ready(&v.model))
}

pub(in crate::agent::delegation) fn scopes(
    v: &Service,
    account: &str,
) -> Result<HashMap<String, Scope>> {
    let mut out = HashMap::new();
    if !ready(v, account)? {
        return Ok(out);
    }
    let template = v.default_policy(account)?;
    let grants = v.grants()?;
    let grants: HashMap<_, _> = grants.iter().map(|g| (s(&g["grantId"]), g)).collect();
    let mut chats: HashMap<_, _> = v
        .chats()?
        .into_iter()
        .filter(|c| chat_id(&c["chatId"]) && v.chat_allowed(c))
        .map(|c| (s(&c["chatId"]).to_owned(), c))
        .collect();
    for policy in v.policies(account)? {
        let id = s(&policy["chatId"]);
        let (Some(chat), Some(&grant)) = (chats.remove(id), grants.get(s(&policy["readGrantId"])))
        else {
            continue;
        };
        if policy["source"] != "owner_gui"
            || policy["accountKey"] != account
            || !yes(&policy["enabled"])
            || yes(&policy["revoked"])
            || yes(&policy["readBlocked"])
            || policy_deadline(&policy) <= v.now()
            || !yes(&policy["modelConsent"])
            || policy["modelFingerprint"] != v.model["fingerprint"]
            || policy["chatRevision"] != n(&chat["permissionRevision"])
            || yes(&policy["inherited"])
                && (template["accountKey"] != account
                    || template["policyId"] != policy["templateId"]
                    || template["version"] != policy["templateVersion"])
            || grant["decision"] != "allowed"
            || yes(&grant["collectionPaused"])
            || read_deadline(grant) <= v.now()
            || !contains(&grant["chatIds"], id)
        {
            continue;
        }
        if let Ok(since) = v.local_read_start_ms(&chat, grant) {
            out.insert(
                id.to_owned(),
                Scope {
                    chat,
                    policy,
                    since,
                },
            );
        }
    }
    Ok(out)
}

pub(super) struct Origin {
    pub pin: V,
    pub context: V,
    pub revision: V,
}

const STALE: &str = "原会话、消息或待办已变化，请从最新内容重新发起。";

impl Origin {
    pub fn from_request(v: &Service, account: &str, r: &V) -> Result<Self> {
        let sources = [
            "focusItemId",
            "sourceTaskId",
            "suggestionId",
            "previousTaskId",
        ];
        fields(
            r,
            &["instruction"],
            &[
                "chatId",
                "messageId",
                "focusItemId",
                "sourceTaskId",
                "suggestionId",
                "previousTaskId",
            ],
        )?;
        valid(
            text(&r["instruction"], 4000)
                && (r["chatId"].is_null() || chat_id(&r["chatId"]))
                && (r["messageId"].is_null()
                    || stable_id(&r["messageId"]) && chat_id(&r["chatId"]))
                && sources.iter().filter(|&&k| !r[k].is_null()).count() <= 1
                && sources.iter().all(|&k| r[k].is_null() || stable_id(&r[k])),
            "请填写委托要求，并核对发起位置。",
        )?;
        let mut pin = selected(r, &["chatId", "messageId"]);
        let mut context = V::Null;
        let mut revision = V::Null;
        if let Some(id) = r["previousTaskId"].as_str() {
            (pin, context, revision) = v.feedback_origin(account, id)?;
        } else if let Some(id) = r["focusItemId"].as_str() {
            let item = v.focus_item(account, id)?;
            let rule = v.focus_rule(account, s(&item["chatId"]))?;
            v.focus_check(&rule)?;
            let mid = items(&item["sources"]).last().unwrap_or(&V::Null);
            allow(
                item["ruleId"] == rule["ruleId"]
                    && item["itemId"] == id
                    && !yes(&item["ignored"])
                    && !yes(&item["deleted"])
                    && stable_id(mid),
                STALE,
            )?;
            pin = json!({"chatId":item["chatId"],"threadId":item["threadId"],"messageId":mid});
            revision = item["version"].clone();
        } else if let Some(id) = r["suggestionId"].as_str() {
            let found = v
                .delegation_suggestions(account)?
                .into_iter()
                .find(|x| x["suggestionId"] == id)
                .ok_or_else(|| safe_error("conflict"))?;
            pin = selected(&found, &["chatId", "messageId"]);
            revision = json!(digest(&found));
        } else if let Some(id) = r["sourceTaskId"].as_str() {
            let t = v.agent_task(id)?;
            allow(
                t["accountKey"] == account
                    && t["taskId"] == id
                    && is_work(&t)
                    && yes(&t["localOnly"])
                    && !yes(&t["bodyDeleted"])
                    && !final_state(&t),
                STALE,
            )?;
            // Do not forward private local notes, raw extraction prompts or
            // progress copied from a possibly revoked source.
            context = selected(&t, &["title", "dueDay", "dueAtMs"]);
            revision = json!(digest(&t));
            if !s(&t["chatId"]).is_empty() {
                pin = json!({"chatId":t["chatId"],"threadId":t["threadId"],"messageId":latest(&t)});
            }
        }
        allow(
            (r["chatId"].is_null() || r["chatId"] == pin["chatId"])
                && (r["messageId"].is_null() || r["messageId"] == pin["messageId"]),
            STALE,
        )?;
        Ok(Self {
            pin,
            context,
            revision,
        })
    }
}
