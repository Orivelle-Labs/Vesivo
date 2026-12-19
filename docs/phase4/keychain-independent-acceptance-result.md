# build23 不依赖钥匙串处理的实际验收结果

本记录对应 Root 于 `2026-11-28T02:56:13.820Z` 保存的安全投影。沿用现有签名 build23，来源 `05b75c729ecb4d08ebafef2fa5536b05d5e9f99b`；本轮没有重新安装、构建或签名。实际 GUI、Native、OS 与退出观察均归 Root，A/B 准备执行材料，C 整理安全投影并完成生命周期七份计数元数据的限定复核，没有重演操作或读取原始数据库行。A 已另行完成升级保存行的有限独立审查，0 未关闭问题；该审查不替代 GUI/OS 观察，也不独立认证 A 自身 Native 实现。

## 生命周期：单实例子项通过，完整项仍未闭合

一次空 profile 主启动及一次 secondary 调用中，第二调用退出码0，sentinel 数据目录未创建，原 Native/worker PID 与进程组保持。观察检查点内账号、模型、策略、任务、调用等业务状态为空，全局暂停、代理关闭。

Root 实际按 Cmd-W 并点击关闭按钮后，自有进程仍驻留，被动库存显示 running。窗口隐藏没有直接证明：后续 App-target AX 查询又返回窗口，该查询可能恢复窗口。名为 `window-hidden` 的收据只是检查点标签；第二次调用或 AX 返回窗口均不能当作托盘恢复。

SystemUIServer 已运行，但选择该应用的 CUA 操作超时 -10005，Control-F8 未改变 AX。真实托盘点击、托盘恢复和托盘暂停同步均未完成；这是工具限制/证据不足，尚未建立产品故障。最终实际 Cmd-Q 后 observer 记录自有进程0，未再查询 App AX；229845ms 内完成本组退出观察，少于20分钟。App 自身退出码和精确 OS 退出时刻未知。物理睡眠/唤醒未运行，完整 lifecycle case 保持 `not_run`。

## 升级：非凭据数据与重复启动子项通过

保留的全合成0.3前像只复制8个文件，原备份未用 SQLite 打开。当前23在副本上正常启动/退出两次。3库33表首次29表精确相等，4个变化表为 `client.agent_policies`、`client.grants`、`client.permissions`、`client.settings`，对应旧共享 profile 安全撤权、历史绑定保留及 revision；消息 schema0→1。第二次32表精确相等，仅 settings 的正常 revision 变化。Native7表两次均精确相等。

合成策略累计 `policy.usage.tokens=7080` 与策略 reserve6341保持；7080不是两条历史 call 的已报用量合计，也不是本轮新增费用。4任务、2条历史模型调用、3条代理操作和3条消息操作保留，未记录任务或操作重放。两次 GUI 均全局暂停、代理关闭，仍显示4任务/1记忆，unknown 任务仍为 unknown，旧会话可见但未选中；没有点击恢复、保存、核对/测试或清除。两次实际 Cmd-Q 后 observer 均为自有进程0，均在各自10分钟内，退出后未查询 App AX。

本次证明数据升级与重复启动子项。副本路径改变路径派生的 service；数据库凭据引用保留不证明当前23实际密钥可读、原 service/ACL 连续或凭据往返。完整 upgrade case 保持 `not_run`。

## 次数、账务和未完成边界

本轮共3次主启动、1次 secondary 调用。工作流发起的飞书、身份、读取窗口、OAuth、模型、业务工具、凭据保存/核对指令、Codex 检测/登录及外部业务写入均为0。这不是 Apple 框架 OS I/O 或 Keychain OS 调用的测量结果，本轮未捕获该遥测。所有运行会话已关闭，各最终 observer 自有进程0。

真实账务未打开或修改：14/18条保守模型尝试、流程21/28、身份37/40；未知135166＋已报2627＝137793，阈值163840，余额26047。合成策略7080/6341不计入真实账务，旧 API 首失败与冻结保持。

当前原生 API 工具闭环、当前凭据往返、Codex 独立启动和真实工具路径、干净 macOS 用户与传递来源、此前未配置 Vesivo 的真实测试用户首次连接、无可用 Codex 的真实环境、托盘/可证窗口隐藏、本人真实睡眠仍未闭合。全目标、main 收口和公开发布均未完成。

结果收据：[生命周期](../../evidence/phase4/native/build23-independent-lifecycle.json)、[非凭据升级](../../evidence/phase4/upgrade/build23-independent-data-upgrade.json)。

安全投影 SHA-256：`570af263ef5c4acccd0b192eed2e7bab9ebe4872bb7d3187b2224f9b9f2c0068`。策略累计口径补充 SHA-256：`c7035c00b69c85fc8dcbe503f2022923ed14e0dba09c7ddf0aaa03be2945ff34`。A 保存行审与 C 保存计数审的私有引用及范围分别保留在两份收据中。
