# Build12 第二次 API 凭据失败：Native 作者源码说明

A 是现有 Native 实现作者；本记录是 source explanation，不是独立代码验收。以冻结产品 `033df915cd588b8ceb777f0f5059d02c2db1036a` 为准，只读指定 real-02 保存材料、两份操作器与现有源码。没有执行 App、SDK、系统/Keychain/UI、网络、模型或测试，也没有重新验证签封。输入与冻结源码摘要见同名 JSON。

保存的唯一模型步骤为 failed，观测耗时60061毫秒；终态 waiting_owner，用量是 `known:false/reservedTokens:11769/diagnosticCode:model_auth_keychain_read`，tool0、第二轮0、写入0。该对象不等于服务已报告用量。精确诊断与冻结控制流仍支持“本次在 HTTP dispatch 前失败”：凭据、当前性、取消、期限及编码通过后才可能执行 `.send()`；HTTP401/403有另一独立诊断。此为源码与保存分类推论，不是新的网络观测。

本次明确的诊断缺口是 `SystemVault::get`（model.rs48–55）把 `get_generic_password` 的任何返回错误统一成同一句 auth；凭据期限、线程启动和 oneshot 失败亦可产生该句。60061毫秒不能严格证明哪个返回点，更不能证明已进入 OS 读取、发生死锁或某个钥匙串状态。可能等待层仍包括调度、secret_gate、协议/指纹/配置的数据库 mutex、Vault.get及结果 fence。现有资料没有新的可证实阻塞实现缺陷。期限后真实读取可继续存在，单 Store 的1个 lease 保持到实际结束；迟到 Zeroizing 结果不会发 HTTP。

本人补充的 `app.vesivo.client.[hash]` 与 `SystemVault::for_directory` 的专用 service 命名形态一致。实际后缀、account、请求程序、该串所处提示字段、按钮与作业阶段未被确定；首报告 scope 类名按 Root 更正为 SystemVault，首文件保留。此有限关联不能视作此前 WebCrypto 缺失默认钥匙串的同一提示，也不构成重试理由。

允许的停机快照显示3库33表、累计模型尝试4、5任务全cancelled、暂停true/代理false；未知冻结为46165，与 Root 所报保留34396加本轮11769一致。Root 正常CmdQ收据记自有进程0、App退出码null。A没有重做旧行前缀、全量前后或冷备树比较；Root新comparison/备份及操作器、AX输出事件由B另审，不当作Native根因。没有因此退还预算或重置计数。

最小后续建议仅是增加固定本地观测：每次调用有界内存 stage（not_started/gate_wait/metadata_check/vault_call/result_fence）及终止类别（timeout/returned_error/job_failure/cancelled），沿已有结果通道区分本地期限与返回错误。vault_call最多证明Rust调用点被到达，仍不证明系统服务已经接收。不得输出密钥、service后缀/account、ID、原错误、路径、URL、上下文或其摘要；不改变权限、默认/搜索钥匙串、信任、profile、沙箱、机器策略、期限、单作业上限、lease和迟到保护、预算或自动重试行为。这只是待审的最小契约建议，未改产品，也未请求真实probe。
