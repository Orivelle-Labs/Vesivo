# 第一阶段验证与证据约定

此目录的夹具和检查器用于离线工程验证，不连接飞书，也不构成真实账号验收。必要项目固定在 `tools/acceptance.mjs` 的 `REQUIREMENTS` 中；不得删除缺失项目来通过门槛。

## 验证类型

|机器值|含义|可以支持的结论|
|---|---|---|
|`local_simulation`|本地模拟|代码在受控夹具下的行为；独立审查和静态交付检查也在此类记录并说明方法|
|`dry_run`|dry-run|锁定 CLI 的版本/help/schema、请求预览；不能证明真实请求成功|
|`real_read`|真实只读|明确授权的真实账号、会话读取与测量|
|`real_write`|真实写入|明确批准的原会话本人发送/回复及平台回查|

`--check` 检查结构与诚实报告约束，允许 pending；`--gate` 同时要求所有必要项目 passed、真实只读/写入、实际测量和独立审查均通过。格式通过不代表阶段完成。检查器无法独立证明证据内容真实性，仍须主 agent/审查者核对私有原始记录。

```sh
node --test test/validation/acceptance.test.mjs
node tools/acceptance.mjs --check
node tools/acceptance.mjs --gate
```

尚未完成真实授权时最后一条应退出 1；这是未满足验收门槛，不是应当通过修改报告消除的工程故障。

## 离线夹具

`test/fixtures/fixture-adapter.mjs` 导出 `FixtureAdapter`、`fixtureBinding`、`fixtureMessage`、`fixtureError`。adapter 遵守 `src/contracts.js` 的语义接口，所有 ID 均有 `fixture-` 前缀，绝无真实数据。

- `new FixtureAdapter({binding,messages,chats,onListPage})`；`calls` 记录结构化请求。
- `queue(method, resultOrFunctionOrError)` 注入一次网络/权限/授权/限流/未知结果或进程异常。函数参数为 `(params, adapter)`。
- 分页使用快照。`onListPage` 可在第一页后插入新消息，随后新时间窗口/重叠读取可发现新增消息。
- 夹具使用严格时间边界 `startTimeSec * 1000 < createTimeMs < endTimeSec * 1000`，用于暴露调用方的秒/毫秒混淆、端点遗漏和同时间戳多消息问题。实际平台边界须以锁定 CLI/平台真实验证为准。
- 相同 UUID 返回同一模拟消息，dry-run 不保存消息。此行为只辅助测试，不能代表平台无限期幂等保证。

现有 15 项测试检查证据门槛、隐私字段、防模拟替代、分页夹具和模拟发送关系。接收游标、重启、发送记录等工程验收须结合实际 `src/state/`、`src/messages/` 的测试结果填写，不能仅因夹具返回预期值而标记它们通过。

## 记录与隐私

`evidence/phase1/acceptance.json` 是提交的脱敏汇总，初始所有项目 pending。每条记录有 purpose、CLI 版本、类型、实际执行状态、账号/会话 alias、输入范围摘要、实际结果、证据指针和限制。真实平台 ID、原始正文、凭据和身份映射只能保存到未跟踪且访问受控的 `.local/`。

公开指针使用仓库相对路径，例如 `docs/phase1/cli-capabilities.md`；私有证据使用 `private://run-01/identity` 等可关联代号，并由主 agent 在 `.local/` 保存代号到实际记录的映射。不要在可提交 JSON 中填写 `.local/` 原始文件内容。检查器会拒绝常见飞书原始 ID、凭据字段和越界公开路径；它不能识别全部隐私，提交前仍需针对 diff 审阅。

真实记录还需 `authorization: {reference: "approval-01", scopeSummary: "…"}`。发送验收的 `verification` 必须含真实消息 ID 的 alias、平台接受、发送人与会话回查；回复还须原消息 alias 和关系回查。`recipientReceived` / `recipientRead` 只有独立证据才填写，平台接受不能自动推断这两项。

测量记录仅支持观测规模：实际会话数、轮询间隔、持续时间、请求数、新消息数、延迟样本及是否发生限流。未发生真实限流应写 `rateLimitObserved: false`，恢复行为注明仅模拟验证，禁止为制造证据进行无必要高频请求。

## 实际验证前的最小授权清单

主 agent 先形成可审阅的真实发送计划，再请求缺失授权：配置实例/应用与本人账号；项目外 Keychain 写入的精确范围；允许列举会话和读取的指定私聊/群；指定原消息；普通发送与回复的逐条正文、身份、数量和目标。其他人发来的消息或可列举会话均不能扩大授权。

私有真实记录应保存执行时间、授权代号、实际 CLI 版本、精确目标/正文、每次请求结果、返回消息 ID、回查身份/会话/关系和错误。提交汇总只描述范围、脱敏关联及可由证据支持的结论。未知发送进入核对状态，不能无条件重发。
