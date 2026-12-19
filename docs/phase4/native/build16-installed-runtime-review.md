# Build 16 本地安装保存材料复核

限定结论：0 个实质问题。A 非 Root 算子作者；本次仅核保存材料，不作为 A 自身 Native 实现的独立验收。审阅基线为 `337fce2895d971f296f428977c445ee629a19b5c`，封包源码为 `1281fcc84f903900fdcb7d5e9a28aac83bb02dc2`；Native、manifest、DMG 及既有独立产物收据摘要见[JSON](../../../evidence/phase4/native/build16-installed-runtime-review.json)。

核对了白名单内 17 份保存 JSON、5 份归档算子的摘要与引用。在内存中仅比较一次 before/after：3 库 33 表，32 表全行一致；唯一变化是 client/settings/revision 增加，其余设置及 Native 7 表全同。保存状态仍为暂停、代理关、身份未核对；5 次历史模型、57833 未知冻结、6 个取消任务、9 项撤销授权及停用策略、群暂停保持。此比较不证明 DDL、索引、触发器或凭据往返。

Root 保存材料记载 About 16、原 Native/worker 各一套及父进程/进程组关联、API 仅元数据和按钮说明可见，未点击检查、测试、保存或连接。两次 CmdQ 工具调用均在派发前 aborted，中间 AX 无变；成功退出来自设置页“退出 Vesivo”。Root 随后观测自有进程为 0，主 App 退出码未知，未做退出后 AX。不能据此称本版 CmdQ 或整项 lifecycle 通过，也未盘点所有系统弹窗或确认钥匙串提示状态。

安装保留旧 15 App、stage 验证及卸载闭合，仅据 Root 保存结果归属。冷备 79 项、6 项权限收紧、2 条固定 vendor 链接不跟随及字节相等，只核算子和结果，未读库存/备份树或重开备份数据库。离线生成器首断言为预期 1 处、实际 2 处；当时算子执行和 App/数据变更均为 0，不列为产品运行失败。先前 build15 单次读取许可仍已消费，不因本次复核返还。

未重跑 App、OS、GUI、SDK、Keychain、网络、测试、签名或挂载，未读 live ledger/数据库或 opaque 认证字节。本次不证明完整凭据升级、首次用户、tray/sleep、API/Codex 或真实读取通过。GUI、OS、安装与冷备事实均归 Root；A 的独立工作仅为保存材料一致性及算子来源核对。
