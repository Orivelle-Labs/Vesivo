//! Compiled-in tool descriptions and routing. Authorization, argument semantics
//! and actual dispatch remain closed checks in approvals, schema and execution.
use super::*;
use serde::Deserialize;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Effect {
    LocalRead,
    LocalWrite,
    ExternalRead,
    ExternalWrite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    module: String,
    effect: Effect,
    pub(super) action: Option<String>,
    authorization: String,
    verification: String,
    pub(super) readback: Option<String>,
    description: Option<String>,
    pub(super) parameters: V,
}

impl Definition {
    pub(super) fn external(&self) -> bool {
        matches!(self.effect, Effect::ExternalRead | Effect::ExternalWrite)
    }

    pub(super) fn external_write(&self) -> bool {
        self.effect == Effect::ExternalWrite
    }

    pub(super) fn reply(&self) -> bool {
        self.module == "messages" && self.action.as_deref() == Some("reply")
    }
}

static CATALOG: LazyLock<Vec<(String, Definition)>> = LazyLock::new(|| {
    // serde_json's preserve_order keeps both declaration and parameter order.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Groups {
        model: serde_json::Map<String, V>,
        internal: serde_json::Map<String, V>,
    }
    let groups: Groups = serde_json::from_str(include_str!("tools.json")).expect("tool catalog");
    let mut entries = Vec::new();
    for (visible, group) in [(true, groups.model), (false, groups.internal)] {
        for (name, entry) in group {
            let tool: Definition = serde_json::from_value(entry).expect("tool definition");
            assert_eq!(visible, tool.description.is_some(), "{name}");
            assert_eq!(tool.external_write(), tool.readback.is_some(), "{name}");
            assert!(!tool.authorization.is_empty() && !tool.verification.is_empty());
            assert!(tool.action.as_deref().is_none_or(|a| ACTIONS.contains(&a)));
            assert!(!entries.iter().any(|(key, _)| key == &name));
            entries.push((name, tool));
        }
    }
    entries
});

// Project explicitly so policy metadata, receipt commands and internal actions
// never become part of the model request or its input budget.
pub(super) static TOOLS: LazyLock<Vec<V>> = LazyLock::new(|| {
    CATALOG
        .iter()
        .filter_map(|(name, tool)| {
            let description = tool.description.as_ref()?;
            Some(json!({"name":name,"description":description,"parameters":tool.parameters}))
        })
        .collect()
});

/// Read-only provider schemas for native request checks, never an authorization.
pub fn agent_model_tools() -> &'static [V] {
    &TOOLS
}

pub(super) fn tools(only: Option<&str>) -> Vec<V> {
    TOOLS
        .iter()
        .filter(|t| only.is_none_or(|name| t["name"] == name))
        .cloned()
        .collect()
}

pub(super) fn tool_definition(name: &str) -> Result<&'static Definition> {
    match CATALOG.iter().find(|(key, _)| key == name) {
        Some((_, tool)) => Ok(tool),
        None => fail("unsupported", "模型请求了未支持的工具。"),
    }
}

pub(super) fn receipt_source(name: &str) -> Option<&'static Definition> {
    CATALOG
        .iter()
        .map(|(_, tool)| tool)
        .find(|tool| tool.readback.as_deref() == Some(name))
}

pub(super) fn reply_action(name: &str) -> bool {
    tool_definition(name).is_ok_and(Definition::reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_tool_bytes_match_the_ten_original_schemas_in_order() {
        // Compact serialization of the pre-catalog tools.json. The archived
        // oracle additionally checks the older memory contract independently.
        assert_eq!(TOOLS.len(), 10);
        assert_eq!(
            sha256(serde_json::to_vec(agent_model_tools()).unwrap()),
            "2f477a8368bdfd1329a5e93961a9416ee30809cf9e6960e2fcea4ac830151a51"
        );
        for tool in agent_model_tools() {
            assert_eq!(tools(Some(s(&tool["name"]))), [tool.clone()]);
        }
    }

    #[test]
    fn only_external_writes_have_a_private_readback() {
        let writes = [
            ("messages_reply", "messages_reconcile"),
            ("calendar_create", "calendar_reconcile"),
            ("messages_react", "messages_react_reconcile"),
        ];
        assert_eq!(CATALOG.len(), 11);
        for (name, definition) in &*CATALOG {
            let receipt = writes
                .iter()
                .find(|(tool, _)| name == tool)
                .map(|(_, readback)| *readback);
            assert_eq!(definition.readback.as_deref(), receipt, "{name}");
            assert_eq!(definition.external_write(), receipt.is_some(), "{name}");
            assert_eq!(
                definition.external(),
                receipt.is_some()
                    || matches!(
                        name.as_str(),
                        "documents_search" | "documents_read" | "calendar_free_busy"
                    )
            );
            assert_eq!(
                reply_action(name),
                matches!(name.as_str(), "messages_reply" | "messages_react")
            );
            if let Some(receipt) = receipt {
                assert!(std::ptr::eq(receipt_source(receipt).unwrap(), definition));
                assert!(tools(Some(receipt)).is_empty());
                assert!(tool_definition(receipt).is_err());
            }
        }
    }
}
