# 第三阶段实现契约与所有权

本契约和 `shared/agent.ts` 为三位实现者同一基线；跨边界变更先向主协调。所有测试仅用脱敏 fixture 和项目内临时目录。真实账号、模型、Keychain及浏览器仅主串行协调，当前均未获新许可。

本机Codex新增切片的文件所有权/协议以[ADR 004](adr-002-local-codex.md)增量为准；主集成分支现为`feature/vesivo-local-codex`，各独立worktree保留。下文初始API形状中的`keyConfigured`兼容项不适用于Codex；当前两模式的元数据必须使用下面的`ready`等共同字段。

|角色|独占写入|分支/worktree|
|---|---|---|
|主|shared/、src/client/、src/cli/、src/messages/、src/state/、根配置、tools/phase3/、docs/phase3/、evidence/phase3/、test/phase3/integration/|feature/vesivo-phase3-agent；.worktrees/vesivo-phase3-agent|
|A 运行时|src/agent/、test/phase3/agent/|feature/vesivo-phase3-runtime；.worktrees/vesivo-phase3-runtime|
|B 原生|src-tauri/（Cargo.lock/根锁变更先协调）|feature/vesivo-phase3-native；.worktrees/vesivo-phase3-native|
|C 界面|client/、test/phase3/ui/|feature/vesivo-phase3-ui；.worktrees/vesivo-phase3-ui|

## AgentRuntime 集成 API（A 导出 src/agent/runtime.mjs）

`new AgentRuntime({db,now,onChange,host,model})` 使用 ClientDatabase 的原生 DatabaseSync 连接；构造同步幂等建 agent_ 表/恢复 running。主将 ClientDatabase user_version 上限升至2。运行时不得关闭共用 db。导出 `snapshot()` -> AgentSnapshot、`handle(method,params)` -> 值或 snapshot、`ingest()` 幂等扫描、`kick()` 启动有界调度、`stop()` 同步取消、`settle()` 等在途、`deleteBodies()` 清所有相关正文、`clearConfiguration(erase)` 撤销/彻底清除、`close()` 停止计时器。`handle` 只接受下表产品方法，原生/worker 和运行时各层验证参数。

host 提供：

- `context()` -> `{accountKey,binding,verified,paused,sleeping,epoch,chats,scopeGranted,model:{fingerprint,ready,protocol,hardOutputTokenLimit,requiresReportedUsage}|null}`。chats 为当前产品 Chat，不能缓存权限。API旧fixture的`keyConfigured`只作API兼容；Codex必须有明确`ready`且不接受密钥字段。
- `listMessages(chatId)` -> 一期规范化消息；仅当前账号。`readGrants()` -> 当前 grant；`readWindow({grantId,chatId})` -> 既有服务路径，运行时不能直接 listMessages 平台。
- `assertBinding(signal)` -> 当前完整本人核验 Promise；有取消后复核。工具调用必须在核验返回后重新检查所有本地条件。
- `tools` 固定函数映射：`documents_search({query,documentIds},ctx)`、`documents_read({documentId},ctx)`、`messages_reply({chatId,text,parentMessageId,sourceDocumentIds},ctx)`、`calendar_free_busy({calendarId,startTime,endTime,timeZone},ctx)`、`calendar_create({calendarId,summary,startTime,endTime,timeZone,attendeeIds},ctx)`；无任意 API。
- ctx = `{task,policy,operationId,authorization,signal,assertAuthorized}`，assertAuthorized 同步重查绑定/策略版本/范围/预算/暂停/取消。外部写前（及回复父消息等待后）必须调用它。messages_reply authorization 为 policy_delegation（真实 policyId/version/参数摘要/approvalId/approvedAt/expiresAt/accountKey/chatId/text/parentMessageId/maxUses1）；一次例外也注明实际来源。
- 工具返回 `{ok,kind?,status?:'accepted'|'verified'|'unknown'|'rejected',data?,evidence?}`。send 工具包含一期账本 operationId/platformMessageId。calendar 写必须持久返回 ID 再回查。unknown 不自动重发。主不从模型输出生成假 owner 授权。

model 提供 `complete(request,{signal})` -> shared AgentModelReply。A 生成 callId，持久预留账本，工具结果以 role tool 返回真实模型下一轮。modelFingerprint 必须等于当前原生元数据。超时、无工具能力/无效结构/越权/超大结果停为可恢复状态，禁止 shell。

运行时至少提供严格工具 schemas：documents_search/read、messages_reply、tasks_create/update/wait、memory_search/remember、calendar_free_busy/create；标准名称见 shared/agent.ts。tasks_create 仅本人明确来源或 owner_gui 指令创建承诺，不能把第三方愿望当本人承诺。tasks_wait 持久等待原因/下次跟进时间，后续信息唤醒同一任务；跟进计数/冷却/时段受策略限制。记忆从工具写入一律保留第三方来源，owner_gui API 才能保存 owner_preference。模型自然语言不能自行宣布核对成功。

## 产品 IPC 新方法（主维护 shared/ipc.ts/schema，B 双层校验，C 调用）

|方法|params|
|---|---|
|agent.configure|{enabled:boolean}|
|agent.budget.save|{budget:AgentBudget}|
|agent.policy.save|AgentPolicyInput|
|agent.policy.revoke|{policyId:string}|
|agent.takeover|{chatId:string,takenOver:boolean}|
|tasks.create|{chatId:string,title:string,instruction:string,dueAtMs:number\|null,completionCriteria:string}|
|tasks.update|{taskId:string,title:string,dueAtMs:number\|null,completionCriteria:string}|
|tasks.control|{taskId:string,action:'pause'\|'resume'\|'cancel'\|'complete'}|
|tasks.get|{taskId:string}（只读，不需expectedRevision）|
|approvals.decide|{approvalId:string,decision:'approve'\|'reject'}|
|memory.save|{memoryId?:string,chatId:string,text:string,kind:'owner_preference'\|'fact'\|'relationship',expiresAtMs:number\|null,allowedChatIds:string[]}|
|memory.delete|{memoryId:string}|

所有更改继续经过 requestId/CAS。ClientSnapshot schemaVersion2/phase3，新增 agent:AgentSnapshot；taskCount/memoryCount 为实际值，sendAvailable/writesEnabled/autonomousEnabled 为实际有效策略/暂停状态，不能只改旗标。Chat 新增 takenOver?:boolean。ModelConfig 新增 fingerprint:string（endpoint/model/原生配置代次的摘要，不含密钥）。老期 snapshot 历史证据不改。

## 私有模型 JSONL（B 原生 + 主 worker）

worker 发 `{event:'model',request:AgentModelRequest}`；原生回 `{nativeModelReply:AgentModelReply}`。取消发 `{event:'model_cancel',callId}`。仅受信任 stdio，renderer 不提供此入口。主提供 NativeModel 桥接 pending/abort/timeout。B 在 worker 输出 reader 中分流模型调用，避免同步阻塞其他请求；可复用专用 thread/runtime。native paused/sleeping/quit/config generation 防旧结果，取消 reqwest future，无重定向。key 不返回任何 Node 或 renderer。模型 endpoint/model 均只读 native store。

原生启动和模型配置/就绪绑定实际变化后向 worker 发 internal `native.modelChanged`，params `{model:{fingerprint,ready,protocol,hardOutputTokenLimit,requiresReportedUsage}|null}`。仅检测程序不发失效事件；inspect/test只有实际绑定/就绪变化才通知，save/delete按实际配置变化通知。主 schema 接受该内部方法但产品入口拒绝。配置更改同时取消旧模型请求；worker 收到后撤销旧配置策略的执行资格。B merge_snapshot 支持 schema2/phase3，注入真实 metadata，保留 phase2 硬禁写分支，不开放通用推理产品方法。

documentSources 保存本人输入的精确官方 docx URL（HTTPS feishu.cn 或子域，路径 /docx/{documentId}，无凭据/query/fragment），其 keys 必须等于 documentIds。平台元数据不含租户来源URL，不能凭token编造链接。首版只支持这些显式选定新版文档内的正文检索，不搜索全组织。

## 实施和审查

主先固定契约提交，然后三个独立 worktree 并行。每个切片提交并由主 --no-ff 集成；必要回归通过才继续。A 审 B/主关键边界，B 审 A/C，主审测试/脚本/证据。审查不自行替自己实现盖章。依赖复用项目内缓存，不并行安装，不读旧私有账号数据库。
