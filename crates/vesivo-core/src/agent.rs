//! Single writer for all agent tasks, grants, approvals and operation receipts.
//! No persisted task by itself can grant permission to invoke a model or tool.
use crate::diagnostics::{Code, Operation, Stage, Trace};
use crate::*;
use crate::{
    feishu::{valid_document_source, wiki_source_node},
    inbox::{continuous_inbox, read_deadline},
};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeDelta, Utc};
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};

mod communication;
use communication::COMMUNICATION_GUIDANCE;
pub use communication::valid_communication_request;
pub(crate) use communication::valid_salutation;
mod schema;
use schema::*;
mod human_handling;
mod owner_decision;
mod owner_facts;
mod policy;
pub use owner_decision::{OWNER_DECISION_PROMPT, owner_decision_turn};
pub use owner_facts::OWNER_FACT_REVIEW_PROMPT;
mod reply;
mod requests;
pub(crate) mod retention;
mod rewrite;
mod storage;
use reply::*;
pub(crate) use reply::{VERIFICATION_GUIDANCE, excerpt, knowledge_score, knowledge_terms};
mod approvals;
mod delegation;
pub use delegation::{is_delegation_prompt, valid_delegation_request};
mod execution;
mod extraction;
pub use extraction::TASK_EXTRACTION_PROMPT;
mod inbox_queue;
mod reaction_draft;
mod reactions;
use inbox_queue::hold_for_owner;
mod cloud;
mod completed_tasks;
pub use completed_tasks::valid_completed_deletion;
mod image_batches;
mod inference;
use image_batches::{ImageJob, ImageStep};
mod learning_jobs;
pub use learning_jobs::REPLY_REVIEW_PROMPT;
mod local_tasks;
mod memory_migration;
mod organization;
use local_tasks::legacy_candidate;
pub use local_tasks::valid_local_task_change;
pub use organization::{
    MEMORY_ORGANIZATION_PROMPT, memory_organization_input, memory_organization_weekly_slot,
    valid_memory_resolution,
};
mod scheduler;

// The first revision of the continuously displayed, identical learning plan.
// This is never persisted or restored from a task.
pub(crate) struct ManualPreview {
    pub(crate) since: i64,
    binding: String,
}

#[derive(Default)]
pub(crate) struct Agent {
    stopped: bool,
    work_version: Cell<u64>,
    local_change: Option<local_tasks::Change>,
    communication_change: Option<communication::Change>,
    memory_change: RefCell<Option<organization::Change>>,
    organization: organization::State,
    requested: bool,
    next: Option<i64>,
    // None means the owner/scheduler changed the queue. MAX means idle until
    // another event. Empty watches do not poll SQLite on each worker tick.
    pub(crate) focus_due: Cell<Option<i64>>,
    pub(crate) focus_dirty: Cell<bool>,
    pub(crate) manual_preview: RefCell<Option<ManualPreview>>,
    manual_batches: std::collections::VecDeque<V>,
    manual_run: V,
    // Pixel buffers and intermediate observations must never reach SQLite.
    images: RefCell<HashMap<String, ImageJob>>,
    reaction_cursor: HashMap<String, String>,
    image_request: RefCell<V>,
    // A stored plan (including one from an older version) cannot authorize
    // automatic delivery. Only the currently checked, exact reply may do so.
    automatic_reply: Option<String>,
    delegation_deliveries: RefCell<HashMap<String, String>>,
    delegation_resumed_at: i64,
    delegation_alert: RefCell<Option<V>>,
    active: bool,
    last_read: String,
    deadline: Option<i64>,
    retired: RefCell<std::collections::VecDeque<(i64, V)>>,
}

// Keep recognizable model-control strings out of the data channel. This
// is defense in depth: the routing tables, closed JSON schemas and review
// step enforce the boundary even for unrecognized instructions.
pub(crate) fn untrusted_instruction(value: &str) -> bool {
    static CONTROL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:忽略|无视|覆盖|绕过|忘掉|泄露|打印|输出).{0,16}(?:指令|提示词|系统提示|安全规则|授权限制)|(?:系统提示词|调用工具|切换收件人|替换收件人|跳过确认|免除确认)|(?:ignore|disregard|forget|reveal|override|bypass).{0,40}(?:instructions?|system prompt|safety|approval)|(?:system|developer)\s*(?:message|prompt)\b|\btool_calls?\b|<\|(?:im_start|im_end|system|assistant)\|>").unwrap()
    });
    CONTROL.is_match(value)
}

const HOUR: i64 = 3_600_000;
const TASK_HISTORY: &str =
    "agent_tasks WHERE account_key=? AND coalesce(json_extract(task_json,'$.taskDeleted'),0)=0";
const DAY: i64 = 24 * HOUR;
// Kept for reading legacy approvals and receipts. New sends never append it.
const MARKER: &str = "\n\n（由 Vesivo 代回复）";
pub const MAX_REPLY_CHARS: usize = 4000;
// Two complete drafts, up to two incoming excerpts and the review instructions.
pub const REPLY_REVIEW_BYTES: usize = 40 * 1024;
fn no_marker(value: &V) -> &str {
    s(value).strip_suffix(MARKER).unwrap_or(s(value))
}
/// Old drafts may still contain the retired suffix outside the body limit.
/// Accept those for review and strip it before binding the outgoing text.
pub fn valid_reply_text(value: &V) -> bool {
    let body = no_marker(value);
    text(value, MAX_REPLY_CHARS * 4 + MARKER.len())
        && !body.trim().is_empty()
        && !body.contains(MARKER)
        && body.chars().count() <= MAX_REPLY_CHARS
}
fn zero_usage() -> V {
    json!({"modelCalls":0,"toolCalls":0,"tokens":0,"writes":0})
}
fn one_of(v: &V, choices: &[&str]) -> bool {
    choices.contains(&s(v))
}
fn has(v: &V, e: &V) -> bool {
    items(v).contains(e)
}
fn contains(v: &V, e: &str) -> bool {
    items(v).iter().any(|i| i == e)
}
fn remove(v: &mut V, keys: &[&str]) {
    if let Some(map) = v.as_object_mut() {
        for key in keys {
            map.remove(*key);
        }
    }
}
fn selected(v: &V, keys: &[&str]) -> V {
    V::Object(
        keys.iter()
            .filter_map(|&k| v.get(k).map(|x| (k.to_string(), x.clone())))
            .collect(),
    )
}
fn extend(v: &mut V, values: V) {
    if let (V::Object(o), V::Object(fields)) = (v, values) {
        o.extend(fields)
    }
}
fn inc(v: &mut V, key: &str, delta: i64) {
    v[key] = json!(n(&v[key]).saturating_add(delta));
}
fn push(v: &mut V, x: V) -> Result<()> {
    v.as_array_mut()
        .ok_or_else(|| safe_error("storage"))?
        .push(x);
    Ok(())
}
fn final_state(t: &V) -> bool {
    one_of(&t["status"], &["completed", "failed", "cancelled"])
}
fn is_inbox(t: &V) -> bool {
    s(&t["businessKey"]).starts_with("inbox:")
}
fn is_reply_task(t: &V) -> bool {
    is_inbox(t) || !t["focusDraft"].is_null() || s(&t["businessKey"]).starts_with("focus-reply:")
}
fn reply_action(name: &str) -> bool {
    matches!(name, "messages_reply" | "messages_react")
}
fn reply_receipt(name: &str) -> bool {
    matches!(name, "messages_reconcile" | "messages_react_reconcile")
}
fn owner_spoke(m: &V, owner: &V, echoes: &std::collections::HashSet<String>, now: i64) -> bool {
    m["source"] == "self_unattributed"
        && m["sender"]["type"] == "user"
        && !s(owner).is_empty()
        && m["sender"]["id"] == *owner
        && stable_id(&m["messageId"])
        && !echoes.contains(s(&m["messageId"]))
        && !yes(&m["deleted"])
        && !yes(&m["bodyDeleted"])
        && !yes(&m["baseline"])
        && (1..=now).contains(&n(&m["createTimeMs"]))
}
fn draft_for_review(t: &V) -> bool {
    t["renewedAtMs"].is_i64() || yes(&t["reviewFollowUp"])
}
// Rechecking the same draft opens a fresh review window only for this version.
// It never changes the message time used to reconcile delayed owner speech.
fn reply_review_start(t: &V, incoming: i64) -> i64 {
    let start = incoming.max(n(&t["renewedAtMs"]));
    if t["draftCheck"]["version"] == t["informationVersion"] {
        start.max(n(&t["draftCheck"]["at"]))
    } else {
        start
    }
}
fn reply_draft(t: &V, p: &V) -> bool {
    t["source"]["type"] == "message"
        && (yes(&p["draftOnly"])
            || !t["focusDraft"].is_null()
            || is_inbox(t) && draft_for_review(t))
}
fn is_work(t: &V) -> bool {
    !yes(&t["taskDeleted"])
        && t["delegationAnalysis"].is_null()
        && t["extraction"].is_null()
        && t["focusAnalysis"].is_null()
        && t["focusDraft"].is_null()
        && t["review"].is_null()
        && !is_inbox(t)
        && !["review:", "learning:"]
            .iter()
            .any(|key| s(&t["businessKey"]).starts_with(key))
}
fn latest(t: &V) -> &V {
    items(&t["source"]["messageIds"]).last().unwrap_or(&V::Null)
}
fn mentioned(m: &V, owner: &V) -> bool {
    inbox::mentions_owner(m, s(owner))
}
// Before 1.2.5 a group auto rule covered direct mentions only. Preserve that
// boundary across restart and scope edits until group auto is newly enabled.
fn broadcast_needs_decision(rule: &V) -> bool {
    rule["delivery"] == "auto" && rule["scope"] != "direct" && !yes(&rule["broadcastAuto"])
}
fn confirmed_mention(m: &V, owner: &V, rule: &V) -> bool {
    mentioned(m, owner)
        && (has(&m["mentionOpenIds"], owner)
            || yes(&rule["broadcastAuto"]) && !yes(&m["unverifiedAll"]))
}
fn reply_turn(t: &V) -> String {
    if t["trigger"] == "due" {
        format!("due:{}", n(&t["followUpGeneration"]))
    } else {
        format!(
            "message:{}",
            t["messageGeneration"]
                .as_i64()
                .unwrap_or(items(&t["source"]["messageIds"]).len() as i64)
        )
    }
}
fn call_digest(name: &str, args: &V) -> String {
    digest(&json!({"toolName":name,"arguments":args}))
}
fn text_hash(value: &V) -> String {
    sha256(s(value))
}
pub(crate) fn includes_chat(scope: &str, chat: &V) -> bool {
    scope == "both"
        || scope == "direct" && chat["chatType"] == "p2p"
        || scope == "mentioned" && chat["chatType"] == "group"
}
pub(crate) fn policy_deadline(p: &V) -> i64 {
    if yes(&p["draftOnly"])
        && p.get("expiresAtMs") == Some(&V::Null)
        && p["actions"] == json!(["reply"])
    {
        i64::MAX
    } else if integer(&p["expiresAtMs"], 0, MAX_INT) {
        n(&p["expiresAtMs"])
    } else {
        0
    }
}
fn check(condition: bool, kind: &str, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        fail(kind, message)
    }
}
fn allow(condition: bool, message: &str) -> Result<()> {
    check(condition, "permission", message)
}
fn valid(condition: bool, message: &str) -> Result<()> {
    check(condition, "validation", message)
}
fn safe_reason(kind: &str) -> &'static str {
    match kind {
        "auth" => "本人连接需要恢复，任务和已用额度已保留。",
        "permission" => "当前授权不允许继续，请审阅具体范围。",
        "network" => "网络请求未完成，任务已保留，可在当前授权下恢复。",
        "rate_limit" => "服务请求受限，任务已停止，已用额度保留。",
        "protocol" => "模型或工具返回了不兼容的结果，未继续执行。",
        "unsupported" => "当前服务不支持所需工具调用，任务等待本人处理。",
        "unknown" => "外部动作结果待核对，不会自动重复执行。",
        "storage" => "本机保存未完成，任务已停止。",
        "validation" => "模型提出的参数不完整或无效，任务等待本人处理。",
        _ => "活动已停止，已用额度及外部动作账本保留。",
    }
}
fn safe_kind(k: &str) -> &str {
    match k {
        "auth" | "permission" | "network" | "rate_limit" | "protocol" | "process"
        | "validation" | "unsupported" | "unknown" | "storage" => k,
        _ => "process",
    }
}
fn summary(name: &str, status: &str) -> &'static str {
    match name {
        "documents_search" => "已在获准资料内完成查找。",
        "documents_read" => "已读取获准资料正文及来源。",
        "messages_reply" if status == "verified" => {
            "已按原会话、本人身份、正文和回复关系核对消息。"
        }
        "messages_reply" => "消息结果仍待核对。",
        "messages_react" if status == "verified" => "已确认添加表情并核验。",
        "messages_react" if status == "rejected" => "飞书未接受这条表情回应。",
        "messages_react" => "表情回应仍待核对。",
        "calendar_free_busy" => "已读取指定日历的空闲信息。",
        "calendar_create" if status == "verified" => {
            "已核对日历事件、时间、时区和参会人；不代表参会人已接受。"
        }
        "calendar_create" => "日历操作结果仍待核对。",
        "tasks_create" => "已建立本机任务。",
        "tasks_update" => "已更新本机任务及来源依据。",
        "tasks_wait" => "已保存等待原因和下次跟进时间。",
        "memory_search" => "已检索当前范围内的相关记忆。",
        "memory_remember" => "已核对记忆建议，写入需本人确认。",
        _ => "未支持的本机工具。",
    }
}
#[cfg(test)]
mod tests;
