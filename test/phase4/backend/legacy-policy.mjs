// A pre-upgrade database can contain these retired fields. Tests seed
// them directly into old rows, never through the current IPC contract.
export const LEGACY_BUDGET = {
  maxModelCalls:20, maxToolCalls:40, maxTokens:20000, maxDurationMs:120000, maxWrites:6,
  maxFollowUps:2, followUpCooldownMs:60000, activeHoursStart:8, activeHoursEnd:22,
};
