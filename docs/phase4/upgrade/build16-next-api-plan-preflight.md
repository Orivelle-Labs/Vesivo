# Build16 下一次 API 方案与私有辅助预检

限定结论：固定方案及 A 的最终 9 份私有辅助源码技术预检通过，0 项未关闭实质问题。方案 SHA256：`7ccb75bb7f04f05181b1e9cce5d1d7c339dc1e121c49672a5a27cfea7d173bab`。本次仅离线 source/recipe review；B 没有执行 phase、测试、App、系统查询、SDK、Keychain、网络，也未读 live DB、实际账本、库存、冷备或认证内容。既有 Runtime 分支仅用于核新辅助的账务兼容，不重新盖独立实现章；未重审 B 此前的执行报告。

首审三项缺口已在 v2 关闭：补显式 requireApproval import，以实际 approved() 的合成 I/O 走门禁；prepare 绑定真实 after.json 及固定闭合 hash，旧文件名不能替代；将合法 total 的账务结算与完整分量的严格成功分开。缺分量仍停止观察并判失败，但已报 total 据实计账，未报分量为 null，不虚增未知冻结。早 terminal 仅保留前缀观察，最终 stopped 的全部调用必须计入；失败后 GUI 停止前若已有第二回合，不抹去、不退旧 57833，也不强索成功专用的第二输入文件。

已核批准前门禁、exact plan/approval ref/安装16 pins、账本先留历史、一次启动及动作前预留、同完整90 scope/owned profile。窗口前关注与 grant 的有效非 null 绝对期限相同，旧 policy 保持停用撤销；窗口终态至少隔1秒再保存同 policyId 新版本，模型前3个期限有效一致。null、错误、失效期限不能借 narrowing 恢复；仅其余不变量全过且未用 grant 的起点过旧，才准一次显式收窄、仅起点后移而到期不变。总1窗/1页/最多1条、API≤2/累计policy7、memory_search≤1、写入/跟进/Codex0、token81920含57833冻结、任务120秒及原Native60秒期限保持；全轮30分钟、发起剩7分钟/授权剩3分钟与终态后5分钟清理分开核对。

watcher/GUI 是收到可观察信号后立即停止，**不是同步组件或工具 fence**；缺 total 的既有生产 hard halt 未变。最终所有已发起调用/工具必须保存并受≤2轮/1tool约束。严格成功仍需2个完整已报用量回合、恰1次实际 memory_search、工具真实结果进入第二输入及匹配文字；waiting_information 不写成 completed，后续显式 cancelled 可以保存。比较只报告保持与临时评估，正常退出、清理和冷备后另行 closure；算子的零 SDK/模型字段仅指算子自身，不代表未来整轮飞书恢复/读取为零，opaque 字节哈希/复制也不是 Keychain API 读取证据。

作者 v1 的9个唯一纯目标分批完成：首8中6过/2 fixture失败，修正2及收紧3均为重叠复验，另1 narrowing 首过。v2 仅5个受影响目标首5/5（3新增、2旧）；跨版本12 unique，不是一次12/12，B 未重跑。原 v1 源、7 logs、apply_patch mismatch/Python shim69未运行body的作者说明均保留；v2 5源 syntax 及3份日志/测试来源摘要已核。最终9源、必要3个产品接口源码、作者来源 hash 相符；摘要见同名 JSON。私有初审 `41fba97d…ca8dd`、终审 `0e471441…626d8` 保留。

按 Root 当前声明，提案仍 false、新 RUN 未创建、实际模型上限仍8/已用5、冻结57833、飞书12/身份22；全局9和本次新增量仍待本人批准。本机 Readable 不证明 API 连通、权限或历史根因，本预检不授予许可，也不记 API 实测通过。
