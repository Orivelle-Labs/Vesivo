# ADR 006 — 按本人新决定采用自签名候选

本页是既有验收验证器引用的历史事实摘要，只适用于对应阶段的环境和权限。现行产品行为见[文档索引](../README.md)，最新结果见[当前候选](release-candidate.md)。当时的次数、额度及操作许可已经结束。

- **apple_signing · replaced**：Owner replaced Developer ID with pinned real self-signed code verification; Apple trust is not claimed.
- **apple_notarization · replaced**：Owner replaced Apple notarization with signed DMG and immutable-byte verification; no Apple submission/Accepted/ticket is claimed.
- **macos15 · removed_by_owner**：Owner explicitly removed actual macOS15 acceptance from this scope. Minimum15.0 is a declaration only, not a passed compatibility test.

机器原始结果：[阶段验收报告](../../evidence/phase4/acceptance.json)。原始回执保持其真实/合成、失败及未知状态，本文不将历史通过外推到当前版本。
