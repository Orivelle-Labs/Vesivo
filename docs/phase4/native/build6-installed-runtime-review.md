# build6 安装后运行限定独立审阅

本轮限定审阅为 0 项实质问题，基于 `4722f266f066c4b5f43c1b351de2a9cf685187c8` 新建独立分支。只读 Root 指定的十份 build6 既存收据/JSON；A 未启动 App、执行 PS/SDK/Vault/DB/网络/测试或重跑 operator，也未读取实时/default profile、日志或后续真实 run。Native 摘要取自 Root 启动记录，本轮未重验产物或安装字节。

A 独立内存比较确认前后 3 库33表及 schema/table 集合同，32 表完整内容一致，唯一变化为 client/settings 的 revision，其为安全整数且非递减。其他设置、connection、requests 及全部 native 表精确保留。独立 after 摘要仍暂停、代理关、未知冻结11200、历史模型调用1、任务1，与 Root comparison 摘要一致；before/after 实际字节摘要也匹配 comparison 引用。

记录内的原 Native/worker 与 Root 给定引用一致，spawn/父进程/独立进程组关联一致。Cmd-W 后仅证明原 Native/worker 保留、应用仍运行：CUA listApps 未提供窗口库存，available=false、visibleWindowCount=null，不能写成可见窗口0或隐藏成功。第二次同环境调用退出码0、无 signal，仍为原 Native/worker 各1；Root 随后实际看到窗口可见。

Root GUI 收据记录版本1.0.0/build6、API配置引用及 keyConfigured 元数据、旧取消任务1/记忆1、暂停/代理关。密钥值未被证明读取、连接未被证明 verified。正常 GUI Cmd-Q 后 OS 收据自有进程0、未做退出后 AX 读取。GUI 与进程事实均归 Root 现场观察，A 只做来源/结构一致性审阅。

此已结束捕获范围的新增授权、身份、模型和外部业务写入均为0；历史模型1与11200冻结均保留。capture-after/compare 的退出码0及私有日志摘要仅按收据引用记录，A 未读日志或执行它们。本审阅不证明完整生命周期、Cmd-W隐藏、Keychain往返、真实API推理、睡眠/唤醒、干净用户或后续真实流程；后续真实操作仍由 Root 串行管理。

十份输入与33表规范化摘要、关联布尔值及观察归属见 `evidence/phase4/native/build6-installed-runtime-review.json`。
