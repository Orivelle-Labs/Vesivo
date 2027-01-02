//! Interpret existing task keys without rewriting stored tasks. Key families,
//! execution state and model routing have intentionally different fallbacks.
//! None of them can replace a grant, a policy or an approval.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Inbox,
    FocusReply,
    FocusAnalysis,
    Review,
    Learning,
    ManualLearning,
    Extraction,
    DelegationAnalysis,
    Delegation,
    Owner,
    Commitment,
    Local,
    Personal,
    Saved,
    Tracked,
    Deleted,
    Other,
}

impl TaskKind {
    pub fn of(task: &V) -> Self {
        let Some((prefix, value)) = s(&task["businessKey"]).split_once(':') else {
            return Self::Other;
        };
        match prefix {
            "inbox" => Self::Inbox,
            "focus-reply" => Self::FocusReply,
            "focus-analysis" => Self::FocusAnalysis,
            "review" => Self::Review,
            "learning" if value.starts_with("manual:") => Self::ManualLearning,
            "learning" => Self::Learning,
            "extract" => Self::Extraction,
            "delegate-analysis" => Self::DelegationAnalysis,
            "delegate" => Self::Delegation,
            "owner" => Self::Owner,
            "commitment" => Self::Commitment,
            "local" => Self::Local,
            "personal" => Self::Personal,
            "saved" => Self::Saved,
            "tracked" => Self::Tracked,
            "deleted" => Self::Deleted,
            _ => Self::Other,
        }
    }

    pub fn conversation(self) -> bool {
        matches!(self, Self::Inbox | Self::FocusReply)
    }

    pub fn owner_work(self) -> bool {
        matches!(self, Self::Owner | Self::Commitment)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelPurpose {
    Default,
    Reply,
    Task,
    Review,
    Learning,
}

/// Only the running native snapshot selects the model. A review or learning
/// job must carry its object. In particular a focus analysis uses Task.
pub fn task_purpose(t: &V) -> ModelPurpose {
    if t["learning"].is_object() {
        ModelPurpose::Learning
    } else if t["review"].is_object() {
        ModelPurpose::Review
    } else if TaskKind::of(t).conversation() {
        ModelPurpose::Reply
    } else {
        ModelPurpose::Task
    }
}

pub(super) fn is_inbox(t: &V) -> bool {
    TaskKind::of(t) == TaskKind::Inbox
}

pub(super) fn is_reply_task(t: &V) -> bool {
    // Also protect older drafts identified by their stored rule alone.
    TaskKind::of(t).conversation() || !t["focusDraft"].is_null()
}

fn separate_analysis(t: &V) -> bool {
    !t["delegationAnalysis"].is_null()
        || !t["extraction"].is_null()
        || !t["focusAnalysis"].is_null()
}

pub(super) fn scheduled_separately(t: &V) -> bool {
    // Reviews use the ordinary queue. Manual and scheduled learning do not.
    yes(&t["localOnly"]) || !t["learning"].is_null() || separate_analysis(t)
}

pub(super) fn is_work(t: &V) -> bool {
    !yes(&t["taskDeleted"])
        && !separate_analysis(t)
        && t["focusDraft"].is_null()
        && t["review"].is_null()
        && !matches!(
            TaskKind::of(t),
            TaskKind::Inbox | TaskKind::Review | TaskKind::Learning | TaskKind::ManualLearning
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_key_families_keep_conversation_work_and_model_routes_distinct() {
        use TaskKind::*;
        for (key, kind, fields, purpose, work, separate) in [
            (
                "inbox:a",
                Inbox,
                json!({}),
                ModelPurpose::Reply,
                false,
                false,
            ),
            (
                "focus-reply:a",
                FocusReply,
                json!({"focusDraft":{}}),
                ModelPurpose::Reply,
                false,
                false,
            ),
            (
                "focus-analysis:a",
                FocusAnalysis,
                json!({"focusAnalysis":"rule"}),
                ModelPurpose::Task,
                false,
                true,
            ),
            (
                "review:a",
                Review,
                json!({"review":{}}),
                ModelPurpose::Review,
                false,
                false,
            ),
            (
                "learning:a",
                Learning,
                json!({"learning":{"manual":false}}),
                ModelPurpose::Learning,
                false,
                true,
            ),
            (
                "learning:manual:a",
                ManualLearning,
                json!({"learning":{"manual":true}}),
                ModelPurpose::Learning,
                false,
                true,
            ),
            (
                "extract:a",
                Extraction,
                json!({"extraction":{}}),
                ModelPurpose::Task,
                false,
                true,
            ),
            (
                "delegate-analysis:a",
                DelegationAnalysis,
                json!({"delegationAnalysis":{}}),
                ModelPurpose::Task,
                false,
                true,
            ),
            (
                "delegate:a",
                Delegation,
                json!({"delegation":{}}),
                ModelPurpose::Task,
                true,
                false,
            ),
            ("owner:a", Owner, json!({}), ModelPurpose::Task, true, false),
            (
                "commitment:a",
                Commitment,
                json!({}),
                ModelPurpose::Task,
                true,
                false,
            ),
            (
                "personal:a",
                Personal,
                json!({"localOnly":true}),
                ModelPurpose::Task,
                true,
                true,
            ),
            (
                "local:a",
                Local,
                json!({"localOnly":true}),
                ModelPurpose::Task,
                true,
                true,
            ),
            (
                "tracked:a",
                Tracked,
                json!({"localOnly":true}),
                ModelPurpose::Task,
                true,
                true,
            ),
            (
                "saved:a",
                Saved,
                json!({"localOnly":true}),
                ModelPurpose::Task,
                true,
                true,
            ),
            (
                "deleted:a",
                Deleted,
                json!({"taskDeleted":true,"localOnly":true}),
                ModelPurpose::Task,
                false,
                true,
            ),
        ] {
            let task = merged(fields, &json!({"businessKey":key}));
            assert_eq!(TaskKind::of(&task), kind, "{key}");
            assert_eq!(task_purpose(&task), purpose, "{key}");
            assert_eq!(is_work(&task), work, "{key}");
            assert_eq!(scheduled_separately(&task), separate, "{key}");
        }
    }

    #[test]
    fn old_or_mixed_rows_keep_existing_field_precedence_and_legacy_guards() {
        use ModelPurpose::*;
        for key in [
            "inbox",
            "inbox-extra:x",
            "other:inbox:x",
            "focus-reply",
            "unknown",
        ] {
            let t = json!({"businessKey":key, "focusDraft":{}, "model":"reply"});
            assert_eq!(TaskKind::of(&t), TaskKind::Other);
            assert!(is_reply_task(&t));
            assert_eq!(task_purpose(&t), Task);
            assert!(!is_work(&t));
        }
        assert_eq!(
            task_purpose(&json!({"businessKey":"learning:manual:x"})),
            Task
        );
        assert_eq!(
            task_purpose(&json!({"businessKey":"review:x","review":true})),
            Task
        );
        let mut t = json!({"businessKey":"inbox:x","review":{},"learning":{}});
        assert_eq!(task_purpose(&t), Learning);
        t["learning"] = V::Null;
        assert_eq!(task_purpose(&t), Review);
        t["review"] = V::Null;
        assert_eq!(task_purpose(&t), Reply);
    }
}
