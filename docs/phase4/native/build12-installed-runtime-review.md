# Build12 安装与本地运行保存材料独立审阅

本次限定审阅未发现实质问题。A 从 `0bbe5dd93869ca1d0dceedce4bee5a31772977d3` 建独立分支，仅审 Root 的三份操作器、18 份既存 JSON 和留存的首次失败操作器。GUI、进程与挂载事实归 Root 现场捕获；A 只核来源、摘要与保存内容，没有复跑现场，也不在此自审 A 的 Native 实现。

封存来源为 `033df915cd588b8ceb777f0f5059d02c2db1036a`，tree 为 `4bf3279f5ae69af1059fe7cd54cc5b94d5384c30`，版本 1.0.0 build12。以下三摘要在 v1/v2 绑定、已安装绑定和启动计划中一致；这是保存元数据一致性审阅，不是新验签。

| 对象 | SHA-256 |
| --- | --- |
| Native | `89443856207bf6a006acaddb72b44b07f40f9afd5e8cc8d57e27faf9c97f4a20` |
| Manifest | `922354708cbdaef9469bc2d8139353ec4d6e1fa9658562e25f2ca5f5826dd7f1` |
| DMG | `6e06b16f108cd0dd3f3a3544d1b9eb778ee93913e661a47a615ad80c1e9a47e7` |

首次安装操作器因 JSON 对象字段顺序误报，在挂载、stage 或替换 App 前停止。保存材料记载 79 项库存语义相同、序列化文本不同、旧 Native 未变。留存脚本及失败收据的摘要与 v1/v2 引用相符；v2 仅新增 `isDeepStrictEqual`、引用 v2 绑定并替换两处库存断言。完整字段、类型、数值和数组顺序仍受比较。操作器继续要求停止、旧 Native 和库存匹配，保留同盘旧 App，stage rename 失败时有条件恢复；替换后写收据或 detach 失败不被描述为整体自动回滚。当前安装的保存挂载收据为 attach 成功、detach 0、观察时已卸载；其中 `originalFailurePreserved=false` 指这次成功执行没有活动错误，未抹去单独留存的首失败。历史 ledger 在本审仅作为绑定内的不透明摘要引用，未重新打开或审核。

A 在内存独立比较 before/after 保存行：3 库、33 表，user_version 和表集合一致，32 表全等。唯一变化表为 client/settings；键集合、行的非 value 元数据不变，仅既有 connection 的 verified→unverified、固定提示“已有连接记录，恢复后核对本人身份。”及非递减整数 revision 改变。其余连接值、表行和设置逐项相等。旧 model calls2、tasks3、冻结22640、暂停和代理关闭保留；与 Root comparison 一致。没有打开 SQLite、冷备树或实时 profile；JSON 行比较不证明 DDL、索引或触发器。

Root 启动记录中的 Native99935、worker119 各一，worker parent99935、group119。两次相同二进制调用分别退出0，保存结果均保留原进程与专用数据目录；这不代表新启动了两套主进程。Root 记录 GUI 版本12、旧取消任务3、记忆1、API 仅配置元数据。CmdW 后缓存为 `noWindowsAvailable`，窗口数量不可得，不能以该缓存单独证明隐藏；随后 Root 观察到重复二进制调用恢复窗口，未做状态栏专用点击。正常 CmdQ 后保存 OS 查询退出0、自有进程0、未作退出后 App AX 查询；App 退出码为 null/未知，不能写成 App exit0。本区间没有新 SDK、授权、身份、模型或业务写入操作。

该结论仅覆盖 Root 操作器及上述已结束区间的保存材料一致性。不提升完整凭据升级、Keychain 往返、首次用户、API/Codex 推理、无可用 SDK 的 API 环境、状态栏、睡眠/唤醒或整项生命周期验收。完整输入与操作器摘要、归属和边界见同名 JSON 收据。
