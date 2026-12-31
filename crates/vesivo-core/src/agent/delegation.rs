//! Owner-confirmed, ongoing work. Inference suggests actions; the local
//! service owns the audience, approval, scheduling and evidence of delivery.
use super::*;

mod actions;
mod analysis;
pub(super) mod delivery;
pub(super) mod discovery;
mod evidence;
mod feedback;
pub(super) mod planning;
mod progress;
mod routing;
mod state;
pub use actions::valid_delegation_request;
use analysis::binding;
pub use analysis::is_delegation_prompt;
use evidence::record_peer;
use state::*;

pub(super) fn managed(t: &V) -> bool {
    t["delegation"].is_object() && s(&t["businessKey"]).starts_with("delegate:")
}

impl Service {
    // One state event only, with no contact names, model text or body. Polls,
    // ordinary checks and subsequent snapshots cannot replay a notification.
    pub(in crate::agent) fn delegation_changed(&self, t: &V, progress: bool) -> Result<()> {
        let kind = match s(&t["status"]) {
            "completed" => "done",
            "waiting_owner" | "paused" | "unknown" | "failed" => "attention",
            _ if progress => "progress",
            _ => return self.changed(),
        };
        self.agent
            .delegation_alert
            .replace(Some(json!({"taskId":t["taskId"],"kind":kind})));
        let result = self.changed();
        self.agent.delegation_alert.take();
        result
    }
}
