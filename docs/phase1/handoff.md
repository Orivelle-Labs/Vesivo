# 一期交接记录 · 飞书消息接口

一期以官方 CLI 1.0.100 验证本人身份、会话发现、历史和增量读取、发送及回复。[验收总表](../../evidence/phase1/acceptance.json)中的 `handoff_contract` 记录了交接结果。

- [身份契约](../../src/contracts.js)将租户、应用、本人和配置实例绑定，防止切换账号后复用旧状态。
- [消息存储](../../src/state/store.js)保留历史基线、游标和操作记录。匹配已知发送记录的本人消息归为 `agent_echo`，其他本人消息保留 `self_unattributed`，避免误判为新来信。
- [发送服务](../../src/messages/send-service.js)区分普通发送与回复，按持久操作 ID 核对平台消息和父消息。结果未知时保留原操作。

当时的实测样本见[验证审查](validation-review.md)。开发命令见 [CLI 运维](runbook.md)，客户端现行规则见[飞书接入](../architecture/feishu.md)。
