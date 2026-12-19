# build5 准备归档 Native 来源核对

未确认 Native 漏项，生产 Native 未修改。来源为 `77d313f65b18f83ea7ff98dc6e53a094523bdfed`，对应冻结 build5 `fbfdfae1e7cbea59214407cfd5b3566f7caa5e94` 的相关实现。本次真实 storage 原因尚未确定，原首失败保留。

凭据桥不按 connection 方法名授权。Native get/set 核对当前 attempt、已接受的 owned profile、worker 未停止；ModelStore 再限制到登记的 pending_credentials 和固定本应用/attempt 恢复项。JS stop/cancel 保留独立存储同意，maintenance 不改 externalProfile，changed snapshot 在 credential 请求前按同一 stdio 顺序输出。没有增加通用 Keychain 入口或放开旧 attempt。

确定的独立后端缺陷是 settle/classify 共用 5 秒，而真实 NativeCredentials request 允许 30 秒；它可能提前拒绝合法回复，但不是实际失败唯一根因的证明。修复由 B 单独负责。

两个现有精确定向目标首次各 1/1 通过、121 filtered、0 ignored：pending-registration MemoryVault 目标，以及 worker native_model_context 目标。前者验证实际 ModelStore 的合成恢复；后者实际调用 context 更新，覆盖 owned/model 条件和旧 revision，其空元数据 fixture 仅构造 SystemVault，未调用 Vault。它们不构成 archive 到真实 Keychain 的端到端证明。

未新增测试、创建镜像 harness 或重跑矩阵；未启动真实 App/SDK、读取真实 profile/Vault/Keychain、联网或重试实际归档。源、命令筛选与两份首次日志摘要见 `evidence/phase4/native/build5-archive-native-review.json`。

B 的非作者源码审阅绑定 `8976e655cee57603fa623ed53717a48f6c8dfe4a` 与作者证据 `6cbde1c20a2cbdac5d817b99532c24be1c6b2cc2`，0 项实质问题。仅将既有 Native 30 秒导出为常量，settle 仍 5 秒，classify 改为 31 秒有限上限；当前 attempt/session、epoch/revision/CAS、严格分类和事务保留逻辑未放宽。三份源码与两份作者首次日志摘要匹配固定来源。新测试为 4 组/8 叶子行为，Node runner 11 项含 3 包装，另有旧保持目标 1 项通过；A 未重跑。真实 JS NativeCredentials 与 mock 时钟不等于 Native/Keychain 实测。

实际首失败保持审绑定 Root `18af48ae9ebcbe773294756dacb7edd463df07fb`。公开失败、只读快照比较器和比较收据摘要均匹配。A 未执行 operator，而是读取允许的既存 before/after JSON 在内存独立比较：前后 3 库33表/schema/table 集合同，31 表完整相等；client.requests 只新增 1 条 failed connection.archivePreparation/storage，所有旧请求行保持；settings 仅 revision 为安全整数且非递减，connection 设置精确保留。独立 after 摘要仍暂停、代理关、11200 冻结、历史模型1、任务1。33份规范化表摘要见同份 JSON，没有输出实际标识、原行或配置值。

错误在模态内未显示、关闭模态后可见，以及 GUI 正常退出后自有进程0，均属于 Root 结构收据的现场观察；A 未重做 GUI/PS，也未读原始 failure/quit 记录、实际 DB/profile/Vault、默认 profile 或凭据。真实 get 值/Keychain 往返及此次 storage 的唯一原因仍未证明。实际归档仍为 failed_stopped，无真实重试、新流程、身份、模型或业务写入；不由本审阅批准重试或升级连接/生命周期验收。
