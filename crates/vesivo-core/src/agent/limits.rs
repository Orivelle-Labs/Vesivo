//! Execution limits for one coordinator turn. These do not grant policy
//! budget, replace transport frame limits, or apply to old ledger entries.
use super::*;

pub(super) const TASK_TIMEOUT_MS: i64 = 120_000;
pub(crate) const FOCUS_TIMEOUT_MS: i64 = 65_000;
pub const MODEL_TIMEOUT_MS: i64 = 60_000;
pub const MIN_MODEL_TIMEOUT_MS: i64 = 1_000;
// Yield before opening another attachment batch near the task deadline.
pub(super) const IMAGE_BATCH_RESERVE_MS: i64 = 40_000;
pub(super) const CLOUD_BATCH_RESERVE_MS: i64 = 15_000;

// These counts belong to the single-task loop, not to provider messages
// already in history or the separate decision, fact and observation passes.
pub(super) const MAX_ROUNDS: usize = 8;
pub(super) const MAX_TOOLS_PER_RUN: usize = 16;
pub(super) const MAX_CALLS_PER_TURN: usize = 4;
pub(super) const ASSISTANT_MESSAGE_BYTES: usize = 32_768;

// Ordinary input includes serialized messages and tools. Image payloads
// have a separate frame budget. Reply review can carry two full drafts.
pub const MODEL_BYTES: usize = 24_000;
pub const REPLY_REVIEW_BYTES: usize = 40 * 1024;
pub const MAX_REPLY_CHARS: usize = 4_000;

pub(super) fn model_timeout(remaining_ms: Option<i64>) -> i64 {
    remaining_ms
        .unwrap_or(MODEL_TIMEOUT_MS)
        .min(MODEL_TIMEOUT_MS)
}

pub(super) fn input_fits(messages: &V, tools: &[V], limit: usize) -> bool {
    json!({"messages":messages,"tools":tools}).to_string().len() <= limit
}
