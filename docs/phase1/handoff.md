# 第一阶段接口与第二阶段交接

> 第一阶段接入验收已通过：28/28必要项、90/90工程用例、最终独立审查与严格gate均通过。本人批准的4条已单次verified，6次get及新两窗已结束，无unknown/重发。许可现已关闭，后续不得重放；真实/模拟与测量限制见 [最终交接](final-handoff.md)。显式develop合并记录以Git历史和会话交接为准，不进入第二阶段。

阶段状态以 `evidence/phase1/acceptance.json` 为准。最终真实结果、模拟边界、90项工程测试、复现与合并条件见 [最终交接](final-handoff.md)；当前文件提供接口细节，后部原目标快照不是最终新目标结果。

实际分支、子 agent 提交、工程验证及待授权事项见 `checkpoint.md`。当前工程离线验收已通过，真实必要项仍 pending。

## 交付边界

`src/contracts.js` 约定 `AccountBinding`、`Message`、`Page` 与结构化 `Result`。账号键包含 platform/tenantId/appId/userOpenId/configInstance，不能只用显示名称或 user ID。对不同账号切换需重做选择、状态与发送许可；项目配置隔离不代表系统凭据隔离。

会话发现保留平台实际 `chatMode` 与可选 `p2pTargetType/p2pTargetId`，不能由请求过滤条件推断返回类型。本阶段选择门槛仅接受普通群和带明确 user 目标/稳定 open_id 的私聊；话题群、机器人目标或缺少元数据保持不可选。目标 ID 仅保存在私有发现结果，不输出到脱敏日志。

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
|本轮新目标与权限实际状态|docs/phase1/current-status-20261123.md|
|本轮权限申请步骤|docs/phase1/permission-application-followup.md|
|连接/开通/鉴权材料总入口|docs/phase1/onboarding-materials.md|
|本次实际步骤与失败恢复|docs/phase1/onboarding-session-record.md|
|研发接入操作指南|docs/phase1/feishu-onboarding-guide.md|
|客户端连接引导状态与文案规格|docs/phase1/connection-guidance-spec.md|
|状态与恢复契约|docs/phase1/state-contract.md|
|可重复执行命令|docs/phase1/runbook.md|
|脱敏验收总表|evidence/phase1/acceptance.json|
|独立审查记录|docs/phase1/validation-review.md|
|唯一设计源|design/approved/ink-blue/vesivo-ink-blue-preview.html|
|独立预览与效果图|design/approved/ink-blue/|
|逐文件原样归档校验|design/approved/ink-blue/manifest.json|

未来客户端应通过上述类型包裹 CLI 进程与本机状态，提供图形化本人授权、会话选择和可撤销的本地动作许可。不要把当前 Node 开发入口原封暴露给普通用户，不允许模型提供任意 CLI argv 或 shell。接入后的 UI 必须复用已定稿结构、间距、字体和墨蓝配色。

后续文档/任务/日历能力只在场景需要且本人批准后启用。当前消息 scope 不等于资料可外发或日历可写；本阶段没有真实建任务或日程。模型 API 配置、长期记忆、任务恢复和菜单栏由后续阶段实现。

## 11-21原目标的历史结果与恢复工作

本人 OAuth、稳定绑定、实际凭据足迹、跨进程恢复和私聊/群聊发现已验证；`evidence/phase1/real-read.json` 是最初快照。实际是 6 页 p2p/9 页 group、15 次会话列表调用，不能当作消息轮询规模或请求量。DPoP 实际为 `macos-keychain/L2`。后续 `message-read.json` 又记录自然 access 过期后的 `needs_refresh → ready`、同用户/应用和持久化期限前移；没有抓取 token 端点原始响应，也不承诺永久静默续期。

本人已选择一条用户私聊与一个普通群，批准最近三天及有限只读观察。真实历史为私聊 104、群聊 35 条，全部是基线、不待回复；text 解码正文共 113 条，post/image 仅元数据，另有 3 条无发送者系统事件。系统消息可有 `sender.id=null`，来源为 system 且不回复；非系统消息仍严格要求发送者。详情见 `message-read.json`，不能把 139 条都当作完整正文。

累计六窗口结束，消息列表 API 总请求 19 次（含失败/诊断），其中连续三轮块为两条会话 / 10 秒等待 / 27,057 ms / 6 次请求；真实干净新进程续读保留消息 ID、基线并推进游标。新消息为 0，没有发现延迟样本，也没有真实限流；真实新消息验收仍 pending，故障和自身发送回流仍主要是模拟。当前入口只限制单次调用，累计六窗口与跨命令间隔由主 agent 协调，后续不能据已有私有许可无限重复命令。

四条精确方案已生成并 dry-run，本人明确本轮只读，不批准发送，也暂不启用缺少的 `im:message.send_as_user`，等后续通知。没有真实发送或回复，没有发送批准记录；提案随附的两轮额外读取也未获授权。28 项验收目前 21 passed / 7 pending，不能合并 develop。不要重复索取已完成的配置/Secret/基础 OAuth；不要再次询问已暂缓发送，直至本人新指示。

第二阶段的登录解析需要区分普通 API `ok/data`、no-wait 裸授权对象与裸 `authorization_complete`。本次 `authorization_complete` 因缺发送 scope 退出 3，但账号/token 已持久化，不能盲目重开授权流程。normalized `authStatus()` 目前只返回已定义的安全子集；本轮 DPoP provider/L2 证据来自安全筛选后的 CLI 原始状态，不代表适配器已输出这些额外字段。未来引导规格描述的是待实现契约，不是当前代码已经提供的连接编排 API；不能提前宣称 UI、跨命令额度或多租户分发方案已完成。

所有真实标识和原始证据留在不跟踪 `.local/`；提交文件仅保留可关联别名。没有 push、tag、main 合并或发布。最终提交与合并状态由真实验收后的交接记录补齐。
