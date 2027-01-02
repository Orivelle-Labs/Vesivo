# Vesivo 过渡版行为基线

由 `node tools/transition/inventory.mjs` 从两份 Git 对象、Rust 契约、源码与旧测试目录生成。方法检查覆盖空库准入、错误种类、版本和事件。业务测试按下表分组，映射本身不证明所有分支已等价。

| 来源 | 提交 | 随包 JS | 普通方法 | 内部方法 | 业务表 |
| --- | --- | ---: | ---: | ---: | ---: |
| v1.0.0 | `15aeb373d7bb4ab39020ae0725fcdb89425a4500` | 22 | 49 | 6 | 28 |
| 接管基线 | `6841d0f36b2f970dd368edea84c5d41e227f8573` | 23 | 52 | 7 | 32 |

- 增加随包模块 `src/agent/focus.mjs`
- 增加方法 `runtime.startup`、`agent.focusSave`、`agent.focusManage`、`agent.focusAction`、`agent.focusList`、`agent.focusSource`
- 移除方法 `memory.samples`、`tasks.review`
- 增加表 `focus_daily`、`focus_items`、`focus_pending`、`focus_rules`

## 模块与测试

旧源码以 `src/` 为根。Rust 路径以仓库为根。最后一列可用作 Cargo 测试过滤条件。

| 业务 | 封存基线 | Rust 入口 | 测试 |
| --- | --- | --- | --- |
| 协议 | `contracts.js`<br>`client/schema.mjs` | `crates/vesivo-core/src/lib.rs`<br>`crates/vesivo-core/src/request.rs`<br>`crates/vesivo-core/src/contract.json` | `regression::` |
| 进程 | `client/worker.mjs`<br>`client/native-credentials.mjs`<br>`client/native-model.mjs` | `crates/vesivo-worker/src/main.rs`<br>`src-tauri/src/worker.rs`<br>`src-tauri/src/external_runtime.rs` | `worker::tests`<br>`transition_tests` |
| 存储 | `client/database.mjs`<br>`state/store.js`<br>`agent/database.mjs` | `crates/vesivo-core/src/storage.rs`<br>`crates/vesivo-core/src/inbox/store.rs`<br>`crates/vesivo-core/src/inbox/accounts.rs`<br>`crates/vesivo-core/src/inbox/retention.rs`<br>`crates/vesivo-core/src/inbox/data/counts.rs`<br>`crates/vesivo-core/src/agent/storage.rs`<br>`crates/vesivo-core/src/agent/retention.rs`<br>`src-tauri/src/data_directory.rs`<br>`src-tauri/src/takeover.rs`<br>`src-tauri/src/update_cleanup.rs` | `takeover::tests`<br>`regression::`<br>`storage::owner_tests`<br>`inbox::tests::accounts`<br>`inbox::tests::retention`<br>`inbox::tests::counts`<br>`agent::tests::history_compatibility`<br>`updates::install::cleanup::tests` |
| CLI | `cli/adapter.js`<br>`cli/agent-adapter.mjs` | `crates/vesivo-worker/src/adapter.rs`<br>`crates/vesivo-worker/src/adapter/build.rs`<br>`crates/vesivo-worker/src/adapter/parse.rs` | `adapter::tests` |
| 连接 | `client/connection.mjs`<br>`client/provisioning.mjs` | `crates/vesivo-core/src/feishu/connection.rs`<br>`crates/vesivo-core/src/feishu/preparation.rs` | `feishu::tests` |
| 客户端 | `client/service.mjs` | `crates/vesivo-core/src/service.rs`<br>`crates/vesivo-core/src/request.rs`<br>`crates/vesivo-core/src/inbox/chats.rs`<br>`crates/vesivo-core/src/inbox/grants.rs`<br>`crates/vesivo-core/src/inbox/data.rs`<br>`crates/vesivo-core/src/inbox/data/topics.rs`<br>`crates/vesivo-core/src/inbox/data/visible.sql`<br>`crates/vesivo-core/src/inbox/data/directory.sql`<br>`crates/vesivo-core/src/inbox/data/thread.sql` | `regression::`<br>`inbox::tests`<br>`inbox::tests::topic_pages` |
| 收信 | `client/inbox.mjs`<br>`messages/poller.js` | `crates/vesivo-core/src/inbox/monitor.rs`<br>`crates/vesivo-core/src/inbox/poll.rs`<br>`crates/vesivo-core/src/inbox/poll/threads.rs`<br>`crates/vesivo-core/src/inbox/mention_settings.rs`<br>`crates/vesivo-core/src/inbox/poll/mentions.rs`<br>`crates/vesivo-core/src/inbox/display.rs`<br>`crates/vesivo-core/src/inbox/paragraphs.rs`<br>`crates/vesivo-core/src/topic.rs` | `inbox::tests` |
| 动作 | `messages/send-service.js`<br>`client/agent-tools.mjs` | `crates/vesivo-core/src/inbox/send.rs`<br>`crates/vesivo-core/src/feishu/tools.rs`<br>`crates/vesivo-core/src/feishu/calendar.rs` | `feishu::tests`<br>`inbox::tests`<br>`agent::tests` |
| 任务 | `agent/schema.mjs`<br>`agent/runtime.mjs` | `crates/vesivo-core/src/agent/schema.rs`<br>`crates/vesivo-core/src/agent/catalog.rs`<br>`crates/vesivo-core/src/agent/tools.json`<br>`crates/vesivo-core/src/agent/task_kind.rs`<br>`crates/vesivo-core/src/agent/limits.rs`<br>`crates/vesivo-core/src/agent/requests.rs`<br>`crates/vesivo-core/src/agent/local_tasks.rs`<br>`crates/vesivo-core/src/agent/completed_tasks.rs`<br>`crates/vesivo-core/src/agent/scheduler.rs`<br>`crates/vesivo-core/src/agent/scheduler/task.rs`<br>`crates/vesivo-core/src/agent/scheduler/turns.rs`<br>`crates/vesivo-core/src/agent/scheduler/maintenance.rs`<br>`crates/vesivo-core/src/agent/scheduler/snapshot.rs`<br>`crates/vesivo-core/src/agent/scheduler/recovery.rs`<br>`crates/vesivo-core/src/agent/execution.rs`<br>`crates/vesivo-core/src/agent/approvals.rs`<br>`crates/vesivo-core/src/agent/inference.rs`<br>`crates/vesivo-core/src/agent/extraction.rs`<br>`crates/vesivo-core/src/agent/delegation.rs`<br>`crates/vesivo-core/src/agent/delegation/actions.rs`<br>`crates/vesivo-core/src/agent/delegation/planning.rs`<br>`crates/vesivo-core/src/agent/delegation/progress.rs`<br>`crates/vesivo-core/src/agent/delegation/delivery.rs`<br>`crates/vesivo-core/src/agent/delegation/discovery.rs`<br>`crates/vesivo-core/src/agent/delegation/feedback.rs` | `agent::tests`<br>`agent::catalog::tests`<br>`agent::schema::tests`<br>`agent::task_kind::tests`<br>`agent_model::tests` |
| 回复 | `agent/commitments.mjs`<br>`agent/reply.mjs` | `crates/vesivo-core/src/agent/reply.rs`<br>`crates/vesivo-core/src/agent/context.rs`<br>`crates/vesivo-core/src/agent/context/conversation.rs`<br>`crates/vesivo-core/src/agent/context/memory.rs`<br>`crates/vesivo-core/src/agent/context/draft.rs`<br>`crates/vesivo-core/src/agent/context/task.rs`<br>`crates/vesivo-core/src/agent/prompts.rs`<br>`crates/vesivo-core/src/agent/image_batches.rs`<br>`crates/vesivo-core/src/agent/inbox_queue.rs`<br>`crates/vesivo-core/src/agent/owner_decision.rs`<br>`crates/vesivo-core/src/agent/owner_facts.rs`<br>`crates/vesivo-core/src/agent/human_handling.rs` | `agent::tests` |
| 学习 | `agent/learning.mjs` | `crates/vesivo-core/src/learning.rs`<br>`crates/vesivo-core/src/learning/batches.rs`<br>`crates/vesivo-core/src/learning/conversation.rs`<br>`crates/vesivo-core/src/learning/knowledge.rs`<br>`crates/vesivo-core/src/learning/handling.rs`<br>`crates/vesivo-core/src/learning/events.rs`<br>`crates/vesivo-core/src/learning/images.rs`<br>`crates/vesivo-core/src/learning/experience.rs`<br>`crates/vesivo-core/src/learning/review.rs`<br>`crates/vesivo-core/src/learning/dedup.rs`<br>`crates/vesivo-core/src/agent/learning_jobs.rs`<br>`crates/vesivo-core/src/agent/memory_migration.rs`<br>`crates/vesivo-core/src/agent/organization.rs`<br>`crates/vesivo-core/src/agent/organization/model.rs`<br>`crates/vesivo-core/src/agent/organization/jobs.rs`<br>`src-tauri/src/worker/organization.rs` | `agent::tests::learning_tests`<br>`agent::organization`<br>`worker::organization::tests`<br>`worker::model_tests`<br>`agent::tests` |
| 群关注 | `agent/focus.mjs` | `crates/vesivo-core/src/focus.rs`<br>`src-tauri/src/focus_notification.rs` | `agent::tests::focus_tests`<br>`agent::tests` |

## 请求、授权与契约

| 方法 | 范围 | 业务入口 | 允许参数 |
| --- | --- | --- | --- |
| `snapshot` | 只读 | 客户端 | 无 |
| `connection.prepare` | 写入需版本 | 连接 | `acceptIndependentStorage` |
| `connection.start` | 写入需版本 | 连接 | `mode` |
| `connection.openBrowser` | 写入需版本 | 连接 | 无 |
| `connection.complete` | 写入需版本 | 连接 | 无 |
| `connection.confirmIdentity` | 写入需版本 | 连接 | 无 |
| `connection.cancel` | 写入需版本 | 连接 | 无 |
| `connection.disconnect` | 写入需版本 | 连接 | 无 |
| `connection.archivePreparation` | 写入需版本 | 连接 | `attemptId`、`confirm` |
| `connection.authorizeTools` | 写入需版本 | 连接 | `capabilities`、`confirm` |
| `chats.discover` | 写入需版本 | 客户端 | `chatType`、`pageToken`、`recent` |
| `chats.update` | 写入需版本 | 客户端 | `processing`、`readMode`、`chatId`、`selected`、`paused`、`marker`、`actions`、`decision`、`expiresAtMs` |
| `documents.resolveWiki` | 写入需版本 | 连接 | `sourceUrl`、`confirm` |
| `reading.inbox` | 写入需版本 | 收信 | `confirm`、`drafts`、`modelFingerprint`、`extendGrantId` |
| `reading.pause` | 写入需版本 | 收信 | `grantId`、`paused` |
| `reading.grant` | 写入需版本 | 收信 | `scope`、`chatIds`、`earliestReadSec`、`expiresAtMs`、`maxWindowsPerChat`、`maxMessagesPerWindow`、`maxRequestsPerWindow`、`minIntervalMs` |
| `reading.revoke` | 写入需版本 | 收信 | `grantId` |
| `reading.run` | 写入需版本 | 收信 | `grantId`、`chatId` |
| `runtime.pause` | 写入需版本 | 存储 | `paused` |
| `preferences.save` | 写入需版本 | 客户端 | `appearance`、`defaultMarker`、`automaticUpdates` |
| `data.messages` | 只读 | 客户端 | `chatId`、`offset`、`limit` |
| `data.operations` | 只读 | 客户端 | `offset`、`limit` |
| `data.deleteBodies` | 写入需版本 | 客户端 | 无 |
| `data.clearConfiguration` | 写入需版本 | 客户端 | `confirm` |
| `data.eraseAll` | 写入需版本 | 客户端 | `confirm` |
| `runtime.startup` | 仅宿主 | 存储 | 无 |
| `runtime.prepareUpdate` | 仅宿主 | 存储 | 无 |
| `runtime.sleep` | 仅宿主 | 存储 | 无 |
| `runtime.wake` | 仅宿主 | 存储 | 无 |
| `runtime.shutdown` | 仅宿主 | 存储 | 无 |
| `native.bump` | 仅宿主 | 存储 | 无 |
| `native.modelChanged` | 仅宿主 | 存储 | `model` |
| `agent.focusSave` | 写入需版本 | 群关注 | `chatId`、`until`、`instruction`、`role`、`keywords`、`notify`、`link`、`modelFingerprint`、`confirm` |
| `agent.focusManage` | 写入需版本 | 群关注 | `chatId`、`action` |
| `agent.focusAction` | 写入需版本 | 群关注 | `itemId`、`version`、`action` |
| `agent.focusList` | 只读 | 群关注 | `day`、`offset`、`chatId` |
| `agent.focusSource` | 只读 | 群关注 | `itemId`、`day` |
| `agent.learnNow` | 写入需版本 | 学习 | `modelFingerprint`、`confirmation` |
| `agent.learning` | 写入需版本 | 学习 | `enabled`、`scheduled`、`hour`、`weekDay`、`modelFingerprint` |
| `memory.manage` | 写入需版本 | 学习 | `memoryId`、`action`、`category`、`text` |
| `agent.configure` | 写入需版本 | 任务 | `enabled` |
| `agent.policy.save` | 写入需版本 | 任务 | `chatId`、`enabled`、`expiresAtMs`、`readGrantId`、`modelConsent`、`actions`、`documentIds`、`documentSources`、`disclosureDocumentIds`、`calendarId`、`attendeeIds` |
| `agent.replies` | 写入需版本 | 任务 | `scope`、`delivery` |
| `agent.drafts` | 写入需版本 | 任务 | `grantId`、`modelFingerprint`、`confirm` |
| `agent.policy.inherit` | 写入需版本 | 任务 | `chatId` |
| `agent.policy.revoke` | 写入需版本 | 任务 | `policyId` |
| `agent.takeover` | 写入需版本 | 任务 | `chatId`、`takenOver` |
| `tasks.capture` | 写入需版本 | 任务 | `chatId`、`messageId`、`title` |
| `tasks.inbox` | 写入需版本 | 任务 | `taskId`、`version`、`action`、`note` |
| `tasks.work` | 只读 | 任务 | `offset`、`limit` |
| `tasks.create` | 写入需版本 | 任务 | `chatId`、`title`、`instruction`、`dueAtMs`、`completionCriteria` |
| `tasks.update` | 写入需版本 | 任务 | `taskId`、`title`、`dueAtMs`、`completionCriteria` |
| `tasks.control` | 写入需版本 | 任务 | `taskId`、`action` |
| `tasks.get` | 只读 | 任务 | `taskId` |
| `approvals.decide` | 写入需版本 | 任务 | `approvalId`、`decision`、`replyText`、`review` |
| `tasks.list` | 只读 | 任务 | `offset`、`limit` |
| `memory.list` | 只读 | 学习 | `offset`、`limit`、`section` |
| `memory.save` | 写入需版本 | 学习 | `memoryId`、`chatId`、`text`、`kind`、`category`、`expiresAtMs`、`allowedChatIds` |
| `memory.delete` | 写入需版本 | 学习 | `memoryId` |

更新准备只在内存中暂停调度。宿主用 `runtime.cancelUpdate` 和原准备请求的 `prepareId` 解除本次暂停，不改动用户的运行设置。
当前 Rust 另提供 `reading.mentions` 单独开关群聊专项收信，`data.topics` 只读查询本群话题。`data.messages` 允许按话题、搜索命中或草稿来源定位消息。
`communication.get` 和 `communication.suggestions` 只读查看沟通偏好与称呼建议。`communication.save` 和 `communication.resolve` 按目标版本或建议依据写入，不授予发送权限。
委托使用 `tasks.delegate` 按动作校验字段、版本和确认，首条与新增对象的消息均须本人审阅。
`tasks.deleteCompleted` 只删除本人确认的已完成任务，按任务列表版本和所选编号整批核对。
`data.resetCounts` 要求当前版本与明确确认，仅重置当前账号的总数和本期新增，不删除消息、正文或发送记录，也不更改待核对状态。

## 静态工具目录

[目录](../../crates/vesivo-core/src/agent/tools.json)中的模型工具按声明顺序提供名称、描述和参数。原生层[独立核对工具白名单](../../src-tauri/src/agent_model.rs)，核心逐次检查身份、策略、权限、额度和参数。表中的动作指策略项，例外仍需单次审批。
表情仅由核心提出逐条审批。外部写入的核验命令仅用于回读原操作，模型不能调用。回复话题由核心按原消息绑定。

| 模块 | 工具和参数 | 模型可见 | 副作用 | 授权要求 | 核验方式 |
| --- | --- | --- | --- | --- | --- |
| `documents` | `documents_search`<br>`query`、`documentIds` | 是 | 外部读取 | `search_documents`<br>仅限本人选定且本次获准读取的文档 | 核对命中文档的标识、来源链接和摘要 |
| `documents` | `documents_read`<br>`documentId` | 是 | 外部读取 | `search_documents`<br>仅限已授权文档，知识库链接另核节点权限 | 核对文档标识、来源链接和正文 |
| `messages` | `messages_reply`<br>`chatId`、`text`、`parentMessageId`、`sourceDocumentIds` | 是 | 外部写入 | `reply`<br>本人逐条确认或有效的自动回复、委托授权，另核到期跟进和资料披露范围 | 回读原会话中的本人消息，核对目标、正文和来源<br>`messages_reconcile` |
| `tasks` | `tasks_create`<br>`title`、`instruction`、`dueAtMs`、`completionCriteria`、`businessKey` | 是 | 本机写入 | `create_tasks`<br>本人指令或本次明确批准 | 按父任务和业务键去重，核对话题和已删除状态 |
| `tasks` | `tasks_update`<br>`taskId`、`title`、`dueAtMs`、`completionCriteria`、`status`、`completionMessageIds` | 是 | 本机写入 | `create_tasks`<br>限当前会话和话题内可更新的任务 | 完成时核对实际收到且绑定到任务的对方消息 |
| `tasks` | `tasks_wait`<br>`reason`、`dueAtMs` | 是 | 本机写入 | 限当前任务，沿用有效策略 | 核对等待原因和跟进时间，只写入等待状态 |
| `memory` | `memory_search`<br>`query` | 是 | 本机读取 | 限当前账号与会话可引用的已确认记忆 | 按适用范围、有效期和相关性筛选 |
| `memory` | `memory_remember`<br>`text`、`sourceMessageIds`、`expiresAtMs` | 是 | 本机写入 | 仅提议知识，由本人确认后生效 | 核对可读消息来源和删除记录，保留待确认状态 |
| `calendar` | `calendar_free_busy`<br>`calendarId`、`startTime`、`endTime`、`timeZone` | 是 | 外部读取 | `calendar_read`<br>限本人指定主日历的忙闲信息 | 核对本人身份、主日历和忙闲回执 |
| `calendar` | `calendar_create`<br>`calendarId`、`summary`、`startTime`、`endTime`、`timeZone`、`attendeeIds` | 是 | 外部写入 | `calendar_create`<br>另核 calendar_read，有参会人时另核 calendar_invite 和允许的标识 | 回读日程、时间、时区和参会人，区分已创建和已邀请<br>`calendar_reconcile` |
| `messages` | `messages_react`<br>`chatId`、`parentMessageId`、`emojiType` | 否 | 外部写入 | `reply`<br>仅由核心绑定本轮原消息和历史表情，必须本人逐条确认 | 回读原消息的本人表情和平台回执<br>`messages_react_reconcile` |

## 宿主请求与窗口

以下 14 个请求由原生入口处理，另计于工作进程方法之外。来源为 [IPC 校验](../../src-tauri/src/protocol.rs)和[宿主分派](../../src-tauri/src/lib.rs)。

| 范围 | 原生请求 | 回归入口 |
| --- | --- | --- |
| API 与路由 | `model.save`、`model.saveChatGPT`、`model.delete`、`model.test`、`model.list` | `model::tests`、`agent_model::tests`、`worker::model_tests` |
| 登录 | `model.login.start`、`model.login.status`、`model.login.open`、`model.login.cancel` | `model_login::tests`、`lifecycle::tests` |
| 更新 | `update.check`、`update.download`、`update.cancel`、`update.install`、`update.openNotes` | `updates::tests`、`updates::handoff::`、`updates::install::`、`takeover::tests` |

跳版拦截发生在业务启动前。单独的 `vesivo_transition` 只允许打开固定过渡版说明或退出。窗口、状态栏、电源和群关注通知分别由 `lifecycle::tests` 和 `focus_notification::tests` 检查。手动覆盖与界面检查见[工程演练](rust-transition.md)。

## 数据与重启

- `messages.sqlite` 的 8 张业务表为 `bindings`、`chats`、`data_counters`、`inbox_traffic`、`message_quotes`、`messages`、`operations`、`sync_runs`
- `client.sqlite` 的 28 张业务表为 `accounts`、`agent_approvals`、`agent_calendar_operations`、`agent_calls`、`agent_contexts`、`agent_document_access`、`agent_events`、`agent_memories`、`agent_memory_proposals`、`agent_memory_source_tombstones`、`agent_memory_tombstones`、`agent_operations`、`agent_policies`、`agent_samples`、`agent_settings`、`agent_tasks`、`discovered`、`focus_daily`、`focus_items`、`focus_pending`、`focus_rules`、`grants`、`inbox_unread`、`permissions`、`requests`、`runs`、`settings`、`usage`
- `native.sqlite` 由原生层持有，模型凭据仅记录引用。接管标记存放于 `client.sqlite.settings.takeover.v1`。
- 只读操作重启后可重新取数。中断写请求保留旧操作标识并进入核验，禁止自动重发。审批和权限重新检查后才能放行。

## 旧用例到回归入口

下表按封存时的 JavaScript 测试文件列出对应的 Rust、界面或封包检查。已下线的操作改测旧请求被拒绝。逐个 JS 参数组合仍以原套件结果为准。

| 原测试文件 | 对应检查 |
| --- | --- |
| `test/cli/adapter.test.js` | adapter::tests |
| `test/github/release.test.mjs` | updates::tests + 保留发布预演 |
| `test/phase2/acceptance-report.test.mjs` | 保留封包与验收检查 |
| `test/phase2/bundle-integrity.test.mjs` | 保留封包与验收检查 |
| `test/phase2/client-database.test.mjs` | takeover::tests, regression::, storage::owner_tests, inbox::tests::accounts, inbox::tests::retention, inbox::tests::counts, agent::tests::history_compatibility, updates::install::cleanup::tests |
| `test/phase2/client-service.test.mjs` | regression::, inbox::tests, inbox::tests::topic_pages |
| `test/phase2/connection-output.test.mjs` | feishu::tests |
| `test/phase2/provisioning.test.mjs` | feishu::tests |
| `test/phase2/worker-process.test.mjs` | worker::tests, transition_tests |
| `test/phase3/agent/group-focus.test.mjs` | agent::tests::focus_tests, agent::tests |
| `test/phase3/agent/runtime.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase3/agent/task-budget.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase3/agent/task-update-step.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase3/agent/wait-result.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase3/agent/wiki-source-runtime.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/integration/acceptance-gate.test.mjs` | 保留封包与验收检查 |
| `test/phase3/integration/agent-adapter.test.mjs` | adapter::tests |
| `test/phase3/integration/agent-tools.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/integration/asset-manifest.test.mjs` | 保留封包与验收检查 |
| `test/phase3/integration/calendar-scopes.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/integration/client-agent.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase3/integration/freebusy-empty.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/integration/native-model-runtime.test.mjs` | worker::tests, transition_tests |
| `test/phase3/integration/native-model.test.mjs` | worker::tests, transition_tests |
| `test/phase3/integration/wiki-adapter.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/integration/wiki-product.test.mjs` | feishu::tests, inbox::tests, agent::tests |
| `test/phase3/ui/codex-model-state.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/model-draft-reactivity.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/product-state.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/settings.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/task-result-history.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/task-source-label.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/wiki-source-async.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/wiki-source-parsing.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/wiki-source-policy.test.mjs` | 保留 Vue 回归 |
| `test/phase3/ui/wiki-source-store.test.mjs` | 保留 Vue 回归 |
| `test/phase4/backend/api-local-diagnostic.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/backend/api-unknown-usage-halt.test.mjs` | agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests |
| `test/phase4/backend/archive-native-credential-budget.test.mjs` | worker::tests, transition_tests |
| `test/phase4/backend/expired-permission-revocation.test.mjs` | inbox::tests |
| `test/phase4/backend/http-rejection-detail.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/backend/local-credential-probe.test.mjs` | worker::tests, transition_tests |
| `test/phase4/backend/model-response-diagnostic.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/backend/owned-runtime.test.mjs` | worker::tests, transition_tests |
| `test/phase4/backend/preparation-archive.test.mjs` | feishu::tests |
| `test/phase4/backend/production-local-tool-preparation.test.mjs` | feishu::tests |
| `test/phase4/backend/saved-config-reauthorization.test.mjs` | feishu::tests |
| `test/phase4/backend/startup-integrity.test.mjs` | takeover::tests, regression::, storage::owner_tests, inbox::tests::accounts, inbox::tests::retention, inbox::tests::counts, agent::tests::history_compatibility, updates::install::cleanup::tests |
| `test/phase4/backend/upgrade-and-onboarding.test.mjs` | takeover::tests, regression::, storage::owner_tests, inbox::tests::accounts, inbox::tests::retention, inbox::tests::counts, agent::tests::history_compatibility, updates::install::cleanup::tests |
| `test/phase4/backend/upgrade-fixture.test.mjs` | takeover::tests, regression::, storage::owner_tests, inbox::tests::accounts, inbox::tests::retention, inbox::tests::counts, agent::tests::history_compatibility, updates::install::cleanup::tests |
| `test/phase4/codex-code-identity.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/codex-observation-events.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/codex-observation-query.test.mjs` | 原生模型与原有诊断套件 |
| `test/phase4/release/acceptance.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/dmg.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/first-release.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/integrity.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/self-signed-artifact.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/self-signed-identity.test.mjs` | 保留封包与验收检查 |
| `test/phase4/release/version.test.mjs` | 保留封包与验收检查 |
| `test/phase4/ui/auth-navigation-diagnostics.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/connection-archive.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/connection-errors.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/conversation-queue.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/conversation-sync.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/feishu-handoff.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/first-connection.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/follow-expiry-draft.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/local-api-credential-check.test.mjs` | 设置页回归见 [model-settings.test.mjs](../../test/phase4/ui/model-settings.test.mjs)，旧操作拒绝测试见 `protocol::tests` |
| `test/phase4/ui/model-auth-reason.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/notices.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/overview.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/owned-connection-script.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/owned-model-template.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/owned-profile.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/quit-feedback.test.mjs` | 保留 Vue 回归 |
| `test/phase4/ui/settings-guide.test.mjs` | 保留 Vue 回归 |
| `test/state/poller.test.js` | inbox::tests |
| `test/state/reply-eligibility.test.js` | inbox::tests |
| `test/state/send.test.js` | feishu::tests, inbox::tests, agent::tests |
| `test/state/system.test.js` | inbox::tests |
| `test/validation/acceptance.test.mjs` | 保留封包与验收检查 |
| `test/validation/adapter-state-integration.test.mjs` | adapter::tests |
| `test/validation/main-boundaries.test.mjs` | regression::, inbox::tests, inbox::tests::topic_pages |
