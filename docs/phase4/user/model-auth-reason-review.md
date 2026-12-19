# 模型认证失败提示窄修

2026-11-25，基线 `ec7e265b221a5e3e4996d06d1ce915d53f1904f6`，分支 `fix/vesivo-model-auth-reason`。主实际 API 尝试返回的 `auth` 在代理层被通用提示重新解释为本人连接故障。本次只改 `AgentRuntime.#infer` 的认证错误文案，不要求用户恢复已验证的飞书连接。

模型 `auth` 固定显示：“模型凭据或访问权限需要核对，请检查模型设置。任务和已用额度已保留。” `reply.ok:false` 和 `model.complete` 拒绝都使用该固定词汇；拒绝路径在原账本/步骤处理后转为安全 AgentError，防止外层再次使用连接提示。其他模型错误、飞书工具认证、政策和取消处理保持原路径。未知的原始错误文本不进入任务或步骤。

`auth` 没有可用子类，不能据此判定 API Key 错误、具体 HTTP 状态或请求已经发出；也不能把未报告用量解释成真实费用为零。本修复不改调用次数、已用量、未知冻结或退款语义。

`node --test test/phase4/ui/model-auth-reason.test.mjs` 定向 4/4 通过，全部为内存 SQLite/合成桥接与工具：

- 真实 NativeModel 类的合成认证回复：飞书绑定仍已验证，任务/步骤指向模型设置，1 次逻辑模型尝试、0 工具、已记 tokens 0、未报告 1 次及未知冻结保留；无自动重试，取消不释放冻结。
- 模型 Promise 拒绝：相同安全提示和冻结保证，调用行仍为 interrupted，不泄漏原始错误。
- 飞书工具认证控制：保持原本人连接恢复提示，已报告的合成模型用量照常结算。
- 推理中本人取消与迟到认证拒绝：任务仍 cancelled、步骤 cancelled，冻结保留，不执行工具。

首轮新夹具曾遗漏配置/建任务后的调度收敛，并误把 ClientService 展示的冻结字段当作 AgentRuntime 原始快照字段；仅修正夹具后完成上述 4/4，生产修复没有为此扩范围。首日志保留 `.local/phase4-model-auth/first-run.log`（SHA `ffbbe893f58fca4125d62ce4ff186a386c1b4da31f0bb42e5d3596963b0b30d3`）；通过日志为 `final-run.log`（SHA `92efe1c5c2361f0ebb5763c1407afa1c6fc9b92d3e758f6e1047bf09bbc04755`）。这是作者定向回归，交主/B非作者审阅，不称独立验收。

`31f7207` 初始窄修运行时源 SHA `388006f278527073cb39820ce5765f1c873ac46f95e71d08a5f689fb516ebcfc`；当时测试源 SHA `30df5fe5842a00e22cfbe3b8f40b58436486e20adc409e70f572f454df9de055`。未重跑广泛历史测试，未构建、安装或调用服务，未读主真实 profile/Keychain，也未改主的实际失败或冻结账本。当前已安装冻结 build2 仍是 `3fa3382`，本提交没有替换该包。

按主追加要求，仅识别 Native `SystemVault.get`/生产 API 推理路径的三条既有固定 auth 原文：钥匙串读取失败 → `model_auth_keychain_read`，非 UTF8 密钥 → `model_auth_key_encoding`，收到 401/403 响应的固定错误 → `model_auth_http_401_403`。该小型白名单保留安全固定原文穿过 NativeModel，并在两条推理失败路径将固定码写入现有 `usage_json.diagnosticCode`、显示对应模型设置提示；不新增 IPC 字段或改 Rust。任意原文、前缀相似文本、错误 kind 或自报 code 都不获信任，未知 auth 继续使用前述通用模型提示。

这只给以后拥有该固定诊断的新调用分类，不能倒推此前没有子类的真实 auth 是哪一种，也不能区分同一 401/403 类的具体状态或推定费用。冻结、取消和重试语义不变。追加后同一合成定向文件 9/9 通过，含三个 Native 固定词汇、Promise 拒绝和伪造诊断负例；通过日志保留 `.local/phase4-model-auth/diagnostics-run.log`。之前的 4 项已包含在这 9 项内，不累加为一次 13 项。
