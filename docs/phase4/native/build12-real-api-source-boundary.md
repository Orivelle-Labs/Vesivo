# Build12 真实 API 失败的源码边界

此记录以 `e050b1a6b71301e01961e3ee0739652477edb49f` 为基线，只固定现有源码结论及 Root 提供的脱敏事实。A 是相关 Native 实现作者；B 闭合 JavaScript 精确映射与新构造启动链。二者不能把作者解释或协作源码分析写成独立实现验收，更不替代 Root 的现场观察。11 份固定源码摘要见同名 JSON。

Root 报告 build12 本轮只有1次 API 请求，约60秒后出现固定凭据提示，tool0、第二轮0，累计 model calls3。保存用量对象是 `known:false/reservedTokens:11756/diagnosticCode:model_auth_keychain_read`；旧未知22640加新11756得到34396。非 null 的未知用量对象不等于服务已报告用量；Root 会保留并更正 watcher 的展示判定，不修改产品账本。本人报告看到了钥匙串访问授权提示，但程序、条目和具体等待层未知，不能推成缺失默认钥匙串。A 未读取本轮私有记录或系统钥匙串。

`src/client/native-model.mjs:12–18` 只在 kind 为 auth 且 Native 消息逐字匹配凭据读取固定原句时派生 `model_auth_keychain_read`；HTTP401/403另有 `model_auth_http_401_403`，泛 auth 不会获得此精确分类。`receive` 和 runtime 从固定本地词汇派生分类，不采信外来 diagnostic 字段。结合 `agent_model.rs:390–500` 的控制流，本轮可归为 HTTP dispatch 前失败：凭据结果、取消/当前性/期限、编码都通过后才令 `waiting_credentials=false`，之后才可能执行 `.send()`。这是源码推论，不是 A 的网络抓取结果。

“凭据阶段”仍包含线程调度、每 Store 在途门槛、secret_gate、协议/指纹/配置的 SQLite mutex 读取、Vault.get，以及返回后的取消/期限/通道 fence，不能由固定提示定位其中某层。期限到达时，真实 OS 读取可能仍未结束；lease 保持到作业实际完成，迟到的 Zeroizing 结果丢弃，不进入 HTTP。此处没有声称能强杀 OS 调用，或给所有 SQLite/pipe I/O 硬期限。

Native `lib.rs:219–240` 在转发取消/暂停前撤销推理；tasks.control/runtime.pause 不取模型或连接操作 gate，也不直接等待 secret_gate。持久化仍要等 worker 收到并处理请求。先前 CmdQ 成功走的是独立前置退出路径，不能证明此前按钮请求已送达。Root 后续确认：原取消入口会打开确认框，曾把入口和暂停放在同一批动作里，未观察确认框后的确认。因此原未落盘现象不能写成已证产品缺陷。

新进程构造有明确启动门槛：ClientService 先把已验证身份改为 unverified 并持久化，再构造 AgentRuntime；后者无活动作业、无 timer、stopRequested=true，构造不 kick。恢复只会本地处理 running，不把 waiting_owner 排队；后续 continuing/ingest/base 要求 verified，tick 只运行 queued，已耗尽 grant 也阻止再读。模型元数据变更执行 stop 而非 kick，CLI adapter 构造不调用 runner。Native fresh Worker 的 model_context 为 Null，模型许可又要求 verified、当前策略和 running 任务；infer 在取凭据/HTTP前检查 current。故在 Root 已确认旧进程退出、正常新构造且只做清理的条件下，源码未发现启动自动 SDK/模型/tool 路径。它不适用于仍在运行的旧实例 reopen，也不保证任意后续 GUI 动作安全。

Root 新提供的清理结果是：补充源码及已停进程证据后，自动审查放行了限定清理重开；实际保存 paused=true、agent=false、4任务全取消，model3/冻结34396不变，随后正常 CmdQ、自有 Native/worker/CLI0。这些都是 Root 报告，A 未追加现场或快照核验。reading/policy revoke、群暂停在 unverified 时仍需身份，Root 未暗中恢复；原19:10许可、身份18/18和其他额度不因本记录延长。本人提出“始终允许”及新单次重试意图，Root 尚在落实新具体 scope，交接时没有第二次 API 重试。

本次只新增两份文档；无产品修改、测试、App/SDK/网络、系统、Keychain、profile 或私有数据操作。不据此宣称凭据往返、真实服务、首次用户或完整生命周期通过，也不授权新的模型/SDK/身份调用。
