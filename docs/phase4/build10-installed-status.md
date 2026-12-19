# build10 已安装与本地验收状态

2026-11-26。1.0.0/build10 已从最终自签名 DMG 安装到 `/Applications/Vesivo.app`，旧 build9 App 和结束后的完整专用数据冷备保留。Root 本地 GUI 与正常退出检查于本轮实测前结束，该安装捕获区间内没有恢复、SDK或模型动作。之后按本人新批准的计划重新打开同一环境，保持暂停/off/身份待核对；第1次新增Codex登录已在config_load阶段失败，未进入认证窗。飞书恢复、消息与模型分项尚未启动，未公开发布。此失败区间随后正常退出，精确自有Native/worker PID均已结束。

冻结源码 `132f4ed2227d5adf04cdd11e36028cf77f2648ab`，tree `3b99adc0e99ef2b3d974e47fca9b9c1a24b4574b`。DMG 为 `.local/phase4-self-signed/candidate-11/Vesivo-1.0.0-build10-arm64-self-signed.dmg`，SHA-256 `d46cf23fb3eb577dbfa4e83d86fb8fef81cd639c71cce6d7a6da7e1bcef0efdd`；Native `7da7537854f4a08ee56b9fd57d9effad4d69007dc98263ea0a4d51f05f23a57a`、manifest `9472c7222bdf51f59ca1c27c7d405a6906c8b31e7b0c062722a731bc011d60e5`。同一 Downloads 专用证书，私钥材料不进入 Git；临时签名链清理后严格复核通过。未 Apple 公证，Gatekeeper exit3 拒绝，不代表默认保护首次打开或真实下载通过。

本版两项改动已进入实际签名产物：API 缺失总用量时，记录实际分量并保留预留后，停止工具计划与下一轮推理；Codex 启动失败仍拒绝，只映射四条固定脱敏原因，不显示或持久化原错误、路径或认证信息。后者用于定位，**尚未证明真实 Codex 启动问题已修复**。

B 的 API 6个唯一受影响离线目标按原批次通过，负例与fixture纠正保留；A 的 Native 3个新增目标及1个既有回归首次分批通过。C 非作者检查两项源码及 Root 最终 DMG：一次实际只读挂载、四个严格签名、34文件/16目录/27资源/18worker、冻结源及 Guide/Notices 全部匹配，0个范围内阻塞。没有把分批目标或重复纠正累加成全量新回归。见[工程来源](../../evidence/phase4/build10-engineering.json)与[最终产物独立审查](ui/build10-artifact-independent-review.md)。

Root 实际见版本10、暂停/off、两条旧取消任务、记忆1及 API 已配置元数据；未回读密钥或点击固定测试、诊断、连接/SDK按钮。正常 GUI CmdQ 后，OS 查询 exit0、自有 Native/worker 为0，App 退出码未知，没有退出后 AX。3库33表只改变既有启动规则要求的 `connection.identityState`（verified→unverified）、固定提示及revision；其余32表及其他设置、模型1、11200未知冻结与任务2保持。A 对12份指定保存JSON及3个操作器独立复核0，未重跑现场或读取实时数据库。见[本地升级](../../evidence/phase4/build10-local-upgrade.json)及[A保存材料审查](native/build10-installed-runtime-review.md)。身份待核对不会自动消耗额度，也不代表删除了已保存连接材料。

此前 build9 已完成同一既有本人飞书 OAuth/身份与近期一窗 baseline，1页、0条消息；这不是干净用户首次开通。累计飞书流程8/8、身份14/14已满；本地归档5/6有1次未用，但当前 ready 配置不应归档。独立Codex文件检测1和启动失败登录1已消耗，核对1尚未使用。模型累计1/8、11200冻结保持，新API2/Codex2及各1次合成记忆工具分项没有执行，也不能借未分配槽重试。历史见[build9结果](build9-installed-status.md)。

下一步需按[具体实测提案](build10-next-real-acceptance-plan.md)取得新增有界许可：先在不消耗飞书身份的环境处理Codex登录准备，再恢复同一已保存飞书连接并运行一窗近期baseline；原模型总量与外部写入0保持。本人已批准原计划8418。首次新增登录在config_load配置检查阶段失败，未开认证窗/推理；登录余2、文件检查余1（额外静态代码元数据核对已保守计入第2次），先查原因，飞书恢复与模型分项仍未用。

干净真实macOS用户及分发来源、此前未配置Vesivo用户首次连接、完整凭据升级、无兼容固定SDK环境下的API、API/Codex真实工具往返、完整生命周期与真实睡眠等仍缺证据。最低15声明保留、15实测已按本人决定移除。完整[矩阵](../../evidence/phase4/acceptance.json)未完成，main不得收口；没有push/tag、上传、Release或渠道切换许可。
