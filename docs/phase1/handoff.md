# 第一阶段接口与第二阶段交接

阶段状态以 `evidence/phase1/acceptance.json` 为准。工程实现、离线测试、真实只读和真实写入是不同结论；未完成真实验收时禁止把本文件当作接入成功声明。当前未进入第二阶段。

实际分支、子 agent 提交、工程验证及待授权事项见 `checkpoint.md`。当前工程离线验收已通过，真实必要项仍 pending。

## 交付边界

`src/contracts.js` 约定 `AccountBinding`、`Message`、`Page` 与结构化 `Result`。账号键包含 platform/tenantId/appId/userOpenId/configInstance，不能只用显示名称或 user ID。对不同账号切换需重做选择、状态与发送许可；项目配置隔离不代表系统凭据隔离。

`src/cli/adapter.js` 的 `FeishuCli({binaryPath,configDir,configInstance,timeoutMs})` 只开放固定飞书消息能力，使用参数数组启动锁定 CLI，禁止任意 shell，所有平台请求明确 user，不自动回退 bot：

| 方法 | 输入摘要 | 成功数据 |
|---|---|---|
| identify | 无 | 稳定本人 ID、租户、应用；不返回 token |
| authStatus | 无 | 脱敏安全状态及续期元数据 |
| listChats | chatType, pageSize, pageToken | items, hasMore, nextPageToken |
| listMessages | chatId, startTimeSec, endTimeSec, pageSize, pageToken | 标准消息分页 |
| getMessage | messageId | message |
| sendText | chatId, text, uuid, dryRun | 平台发送结果或预览 |
| replyText | messageId, text, uuid, dryRun, replyInThread=false | 平台回复结果或预览 |

错误类别：business / permission / auth / rate_limit / network / process / protocol / validation / unknown。写入的网络/进程不确定失败需要 `resultUnknown`，不能直接变成确定失败。CLI 成功信封 `ok=true` 与原始 OpenAPI `code=0` 不等价；详细输出解析与缺失 schema 的处理以 CLI 能力文档为准。

## 本地消息与发送接口

`StateStore({dbPath,binding})` 位于 `src/state/store.js`，`MessagePoller({adapter,store,...})` 位于 `src/messages/poller.js`，`SendService({adapter,store,...})` 位于 `src/messages/send-service.js`。精确签名和状态转移见 `state-contract.md`。

- `selectChat(chat,{historyStartSec})` 显式选定会话；首次 `syncChat` 为 baseline，消息只用于上下文，不成为待回复队列。时间请求为秒，平台创建时间归一为毫秒。
- 轮询采用固定截止、重叠、全分页和 messageId 去重。整个窗口成功后在一个事务中写消息与游标；失败不推进。新运行可续读，有界重试与停止。
- `prepare` 需要精确本人授权，绑定账号、会话、正文、原消息、次数和授权来源。发送前持久化 sending，响应 accepted 和回查 verified 分开。`platformMessageId` 是发送记录字段，不能误用接收模型的 `messageId`。
- 进程中断或网络超时保留 unknown，不自动重发。候选消息必须由本人明确关联并核对 ID、会话、sender、正文与回复关系；正文相同不能作为唯一证据。
- 已知发送记录的消息 ID 可标记 `agent_echo`。其他 sender=本人 的消息保留 `self_unattributed`，不能直接判定为手动发言。第二阶段/三阶段使用这个来源接口实现人工接管。

平台幂等去重有长度和一小时窗口约束，本地逻辑操作记录长期保存，不承诺跨任意时间的平台恰好一次执行。该基础实现尚未承诺捕获全部旧消息编辑、撤回、附件内容或所有话题变化；见能力文档的准确覆盖范围。

## 第二阶段读取位置

|内容|位置|
|---|---|
|已确认产品范围|docs/phase1/product-decisions.md|
|公共类型|src/contracts.js|
|CLI 版本、来源、校验|config/cli-lock.json|
|CLI 权限/凭据/输出/事件限制|docs/phase1/cli-capabilities.md|
|状态与恢复契约|docs/phase1/state-contract.md|
|可重复执行命令|docs/phase1/runbook.md|
|脱敏验收总表|evidence/phase1/acceptance.json|
|独立审查记录|docs/phase1/validation-review.md|
|唯一设计源|design/approved/ink-blue/vesivo-ink-blue-preview.html|
|独立预览与效果图|design/approved/ink-blue/|
|逐文件原样归档校验|design/approved/ink-blue/manifest.json|

未来客户端应通过上述类型包裹 CLI 进程与本机状态，提供图形化本人授权、会话选择和可撤销的本地动作许可。不要把当前 Node 开发入口原封暴露给普通用户，不允许模型提供任意 CLI argv 或 shell。接入后的 UI 必须复用已定稿结构、间距、字体和墨蓝配色。

后续文档/任务/日历能力只在场景需要且本人批准后启用。当前消息 scope 不等于资料可外发或日历可写；本阶段没有真实建任务或日程。模型 API 配置、长期记忆、任务恢复和菜单栏由后续阶段实现。

## 未完成真实项与恢复工作

真实账号授权、凭据实际写入/续期、私聊和群聊发现、选定会话有限历史/增量、四次批准发送/回复及测量都需要本人准备并明确授权，按 `authorization-request.md` 办理。没有这些证据不能合并 develop。当前没有真实轮询规模、延迟、请求量或限流恢复数字可报告。

所有真实标识和原始证据留在不跟踪 `.local/`；提交文件仅保留可关联别名。没有 push、tag、main 合并或发布。最终提交与合并状态由真实验收后的交接记录补齐。
