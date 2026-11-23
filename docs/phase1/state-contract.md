# 本地消息状态与发送接口

这是第一阶段开发验证层，Node 24 ESM 与内置 `node:sqlite`，不要求安装第三方包。仅本机 `.local/` 中保存真实绑定、正文、授权和数据库，禁止提交。以下测试数据全部虚构，不构成真实租户验收。

## 账号、会话与状态

`StateStore({dbPath, binding, now?})` 从 `src/state/store.js` 导出。`binding` 为 `src/contracts.js` 的完整 AccountBinding；`accountKey` 对平台、租户、应用、本人 open_id、配置实例的有序元组做 SHA-256。切换任一字段得到独立游标、接收消息和发送记录；调用方在真实操作前须用当前授权身份核对绑定，不能仅信任缓存 JSON。

使用 `store.selectChat({chatId,chatType:'p2p'|'group'}, {historyStartSec})` 明确选择会话与有限历史起点。名字不参与身份判断。历史起点不可在既有会话上修改，避免把历史误标为新消息。`store.getChat(chatId)` 返回 `{chatId,chatType,historyStartSec,checkpointSec,baselineDone}`。`listChats()` 仅返回本人已经明确选定的会话，不代替平台发现列表。

`store.listMessages(chatId)` 返回规范化消息及 `baseline`、`eligibleForReply`、`firstSeenMs`、`source`。`source` 取 `system`（平台系统消息）、`agent_echo`（发送记录的已知 ID、本人发送者、正文、会话与回复关系全部相符）、`self_unattributed`（本人但未能归因）或 `peer`。不能把 `self_unattributed` 直接当成人工发言，也不能仅凭正文或 sender 判定代理回流。`eligibleForReply` 是读取投影时按最新归因计算的候选标记：只有原落库标记允许的增量消息且当前 `source==='peer'` 才为 true；基线、代理回流、未归因本人消息及系统事件始终为 false。后续阶段仍需内容、类型与动作授权检查，该标记不是自动回复许可。

SQLite 的原始 `eligible_for_reply` 保留首次可见时的基线/增量事实，不依赖更新旧记录来修正归因。unknown 发送先落库、随后通过已知收据或本人明确关联候选 ID完成严格核对时，`source` 可以从 `self_unattributed` 变为 `agent_echo`；两种状态的公开候选标记都为 false，无需数据迁移、改游标或再次抓取消息。另一位参与者使用相同正文但不同平台 ID，仍按其真实来源作为 `peer` 增量候选，不能以同正文去重或排除。

仅 `msgType === 'system'` 的消息允许规范化后的 `sender.id=null`，表示平台没有提供可归因发送人；`sender.type` 仍要求非空（adapter 将平台空类型规范化为 `system`，非空报告类型原样保留）。非系统消息继续严格要求非空 `sender.id/type`，其他 ID、会话、毫秒时间和正文类型检查不放宽。系统消息按 `messageId` 正常持久化与去重，和窗口游标原子提交，但来源始终为 `system`，基线和增量的 `eligibleForReply` 都为 false。即使系统事件带有本人发送者字段，也不能把它归为人工发言、本人消息或代理回流。

其他只读接口：`listSyncRuns(chatId)`、`getOperation(operationId)`、`listOperations()`、`binding`、`accountKey`。`close()` 关闭数据库并释放锁。底层写入方法是内部组件接口，不能暴露为聊天可调用动作。

文件数据库设为 0600，父目录新建为 0700；不会修改既有父目录权限。WAL、SHM 和锁也必须保存在 `.local/` 中。单个数据库有进程所有权锁；存活的其他进程不能打开同库。崩溃后锁 PID 不存在时可恢复，无法确认所有权或 PID 被复用时拒绝打开，须人工核查。新进程取得锁后把该绑定遗留的 `sending` 置为 `unknown`，保留 uuid 和操作 ID。SQLite 事务保证消息与游标、同步统计一起提交。

## 有限历史与增量

`MessagePoller({adapter,store,overlapSec=2,pageSize=50,maxPages=100,maxRetries=3,baseBackoffMs=500,maxBackoffMs=30000,now?,sleep?})` 从 `src/messages/poller.js` 导出。

`await poller.syncChat(chatId,{endTimeSec?,signal?})`：

- 固定整数 Unix 秒的 `endTimeSec`（默认当前秒，不可未来），整个分页过程不移动该边界。消息时间保留整数毫秒。第一次从本人批准的 `historyStartSec` 请求；后续从上次 checkpoint 前 `overlapSec` 秒补读，并夹到批准的最早起点，绝不为了边界保护额外读取更早一秒。官方文档未明确端点包含性；离线替身以严格开边界验证，真实端点仍待观察。首次恰好等于最早起点的消息不保证包含；需要纳入该端点时应先由本人批准更早的读取起点。后续恰好等于先前 end 的消息由范围内重叠补读覆盖。
- 完整分页并检查 token，按平台 `messageId` 去重，同一毫秒的多条消息不靠时间戳去重。仅接受已选会话消息；超过固定截止的消息留给后续重叠窗口。
- 首次成功提交是上下文基线，所有基线消息 `eligibleForReply=false`；读取或分页失败不保存部分结果、不推进游标。后续新增才标记为增量，重复历史保持原分类。
- 读请求仅网络/限流失败可有限重试；权限/授权失败立即返回。退避最大 30 秒（可配置），平台 Retry-After 超过预算则返回原限流结果，不提前重试。AbortSignal 传入在途 adapter，并在请求与等待前后检查。到达分页上限、重复 token、协议错误都保持原进度。

成功返回 `Result`，`data={chatId,baseline,insertedMessageIds,checkpointSec}`，`meta={baseline,startTimeSec,endTimeSec,requestCount,pageCount,retryCount,duplicateCount,insertedCount,observedLatencyMs,startedAtMs,completedAtMs}`。首次基线不报告“新消息发现延迟”。增量延迟为新落库完成时刻减平台创建时刻，包含轮询和分页成本；仅描述观测条件，不能叫实时推送。

`run({chatIds,intervalMs=5000,maxCycles=1,signal})` 串行处理显式会话，最少间隔一秒、有限正整数轮数，一次窗口失败即停止；不会持续自主处理或发送消息。成功 `data={results,stopped,intervalMs,chatCount}`，`results` 中保留各窗口统计。中止不会修改未完成窗口。

重叠轮询覆盖创建消息，不能保证晚于重叠窗口才可见的消息、全部编辑/撤回历史或无限规模。定期重读很久以前的历史、附件下载和 bot-only 事件消费不在实现范围。

## 精确发送授权与记录

`SendService({adapter,store,now?})` 从 `src/messages/send-service.js` 导出。调用方提供由本人客户端设置产生的精确授权对象，不能从其他参与者的聊天中生成授权：

```js
const authorization = {
  approvalId: 'owner-approved-action-1',
  approvedBy: 'user',
  source: 'user_config',
  approvedAt: '2026-11-21T00:00:00.000Z',
  accountKey: store.accountKey,
  identity: 'user',
  chatId: 'selected-stable-chat-id',
  text: '本人批准的精确正文',
  parentMessageId: null, // 普通回复时为精确原消息 ID
  maxUses: 1,
  expiresAt: '2026-11-21T01:00:00.000Z' // 可选；提供时必须有效且未过期
};
const operation = sends.prepare({operationId:'logical-operation-1',chatId:authorization.chatId,
  text:authorization.text,parentMessageId:authorization.parentMessageId,authorization});
```

`prepare()` 本地保存不可变操作；重用同 operationId 不能更改正文/会话/授权。`uuid` 由存储生成并永久保留，不接受外部改写。每个绑定的 approvalId 只能关联一个逻辑操作，平台一小时幂等窗口之外仍受本地记录保护。无效日期、未来批准时间、过期许可、其他账号、bot 身份、聊天来源及 maxUses>1 均拒绝。

`await sends.dryRun(operationId)` 调用 CLI dry-run，不改变 `prepared` 状态，不消耗发送次数，不产生真实消息 ID。正文通过 adapter 的结构化参数传递。

`await sends.dispatch(operationId)` 仅允许 `prepared` 一次。普通回复在写入前先用 `getMessage(parent)` 核对原消息确实属于获批会话，避免飞书回复 API 按父消息 ID 把消息发到其他会话。之后先持久化 `sending` 再调用明确 user 身份的 send/reply，线程回复固定为 false。收到成功信封及消息 ID仅记 `accepted`；缺 ID、错误身份、网络/进程/协议异常或中断记 `unknown`。已接受/拒绝/未知/发送中的同一操作禁止再发。确认的业务、缺权、授权、限流拒绝记 `rejected`，也不自动重发。

`await sends.reconcile(operationId)` 只读回查已返回的 `platformMessageId`。若 CLI 成功信封已有合法 `om_` ID、但其余字段无法规范化，adapter 会返回 `protocol + resultUnknown + platformMessageId`；SendService 私有持久化符合 `^om_[A-Za-z0-9_-]+$` 的 ID并保持 `unknown`，允许直接按该 ID回查，不丢弃已有收据，也不据此标记 accepted/verified 或重发。核对消息 ID、目标会话、本人 user 发送者、精确文本和 parentId，一致后记 `verified`，其含义只到平台读回核对，不证明对方收到或已读。`unknown` 若没有平台 ID保持待核对；不按相同正文自动认领。本人可先提供从平台记录明确关联的候选 ID，再调用 `reconcile(operationId,{candidateMessageId,candidateApprovedByUser:true})`，仍需完成全部精确核对。

`getOperation` 返回 `operationId,chatId,text,parentMessageId,authorization,uuid,status,platformMessageId,lastResult,createdAtMs,updatedAtMs`。日志不得直接打印这个私有对象；面向提交证据只导出脱敏关联 ID和状态摘要。

## 离线验证

在功能 worktree：`node --test test/state/*.test.js`。测试覆盖完整分页、同时间戳、固定截止、重叠重复、后页失败、消息/游标事务回滚、断网重试、权限/授权失败、限流退避/上限、停止、文件持久化重启、账户/租户/应用/配置隔离、单实例锁、发送授权、未知结果不重发、回查精确性、回复跨会话防护、本人回流及 dry-run。测试文件临时目录全部位于本项目 `.local/`，完成后删除；没有真实账号或真实发送。
