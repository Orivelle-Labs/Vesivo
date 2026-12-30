//! Owner-confirmed, ongoing work. Inference suggests actions; the local
//! service owns the audience, approval, scheduling and evidence of delivery.
use super::*;

mod actions;
mod analysis;
pub(super) mod delivery;
pub(super) mod discovery;
mod evidence;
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
