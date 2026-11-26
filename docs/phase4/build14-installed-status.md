# build14 安装与本地验证结果

2026-11-26。1.0.0/build14 已完成同证书签封、独立产物核对、13→14本地安装和无活动窗口子项，应用已正常退出。当前版本包含已离线复现并修复的期限草稿覆盖路径；未在真实账号中复验日期控件保存，也不能据此确定build13的expiry=null原因。**API凭据调用超时和Codex受管偏好同步问题仍未解决。** 本轮新增恢复、身份、模型、工具及外部写入均0；累计模型5/8、未知冻结57833、飞书12/12、身份22/22。

冻结源`6eb5e7452583183f9c77bd80f6f512d110cafb84`，tree`358179646b69ef2a4074c97048d74f397b441f8b`。DMG `.local/phase4-self-signed/candidate-15/Vesivo-1.0.0-build14-arm64-self-signed.dmg`，SHA256 `057595bd2af5c0d8b4212a70b3bdea39f2d8dc3f56be7d9949dc5fe2637031fd`；Native `2f296556fbc57fd27d8e042daf247fb669e23d6217fbe12979b7808f0b9faa44`，manifest `72833f273cf9a93c20a4822cd4708e3388ed066e577f422a802efcb9ece6ca2c`，artifact.json `f25ce43f19be5b88fa64b159e5f16d53a740fd12d1491044a4c8df7722be33c5`。

除期限草稿修复和版本号外，Native业务、模型桥及代理实现保持。C实际SFC/Vue/Pinia合成IPC组件最终6个唯一目标及typecheck通过，B对固定14f21非作者审查0未关闭实质问题；旧Native7与桥29仅保留其原历史来源，没有重跑冒称14新测试。离线locked构建、签名Node/V8/SQLite与CLI固定版本smoke通过，新CLI版本进程单列构建检查，不算账号/模型调用。见[修复来源](follow-expiry-draft-fix.md)及[候选计划](build14-candidate-plan.md)。

签封沿用Downloads内同一专用身份，私钥未进Git；项目临时链清理与清理后严格验证通过。A独立核Root新产物，一次只读挂载，4项strict、证书双pin/用途/最小entitlements、34文件/16目录、27资源/18worker与冻结来源一致，finally卸载、本次挂载0。A是Native作者，本次只作非作者Root产物核对，不自盖自身实现审查章；新UI由B负责非作者源审。Guide/Notices保持原封存摘要。没有Apple公证，Gatekeeper仍exit3拒绝，未改默认链、信任或隔离。见[产物复核](native/build14-artifact-independent-review.md)。

安装沿同一App、数据、证书的既有升级范围。前像为已关闭13的完整79项冷备、原Native和账本；首算子生成器被旧版本注释守卫拦下，未写出installer/launcher，也未安装。正确prepare已完成且未重跑，随后修正注释并由B对最终算子/绑定作有限技术预检0确定问题，该复核不代本人授予许可。最终DMG只读挂载复制唯一暂存App并严格核对后，旧13 App原子保留至`.local/phase4-acceptance/owned-build14-upgrade/installed-build13.app`，再替换目标，finally卸载；未删quarantine。见[本地范围](build14-local-upgrade-plan.md)。

受控启动显式使用原专用数据、普通Native环境及既有子程序owned profiles，无额外父sandbox。Root实际About显示“Vesivo Version 1.0.0 (14)”，Native/worker各1；界面暂停/off、策略0、6历史取消、记忆1，身份待恢复。次实例154ms以exit0返回且原PID保持；CmdW后AX为noWindowsAvailable、OS仍原进程各1；同二进制134ms以exit0恢复原窗口，仍暂停/off。最后正常CmdQ，15:35:56Z按本轮Native/worker进程组及安装路径核自有0，主App退出码未知，未作退出后AX查询。没有连接、模型保存/测试或代理启用操作；SDK0只限已控操作序列，不是全宿主进程总查询。实际托盘与本人睡眠仍未做，不把二进制恢复当托盘点击。

3库33表中32表逐行精确，仅settings出现既有启动的verified→unverified、固定恢复提示及revision非递减；Native7表、完整绑定、历史模型/任务/上下文/消息/记忆、预算和冻结保持。6任务取消、策略及全部9读取许可撤销、群暂停、paused/off保持。新完整冷备79项字节/类型/路径/链接目标一致，6处权限收紧、2固定vendor链接不跟随，未重新打开备份库。库存哈希/复制包括自有不透明认证字节，不等于经凭据接口取回、解析或展示密钥。A对Root算子/保存材料作有限非作者复核；GUI/OS及库存结果归Root现场。见[本地验证收据](../../evidence/phase4/build14-local-upgrade.json)和[保存材料复核](native/build14-installed-runtime-review.md)。

最后实际API仍为[build13](build13-api-real-result.md)首回合60047ms的vault_call_timeout，工具/二回合/写入0；57833未知冻结不是已确认实耗，不能退款或记为已知0，本轮钥匙串提示反馈仍缺。Codex最后实际11失败managed_preferences_sync，14无新检测/登录/推理。剩余3个总模型槽不足以完成API/Codex各两个全新回合，后续必须重新核对具体额度，不自动挪用未用回合。干净用户和真实分发来源、首次连接、完整凭据/代表性0.3升级、无兼容SDK环境API、完整生命周期与真实睡眠等原缺口继续保留。最低15声明保持，15实测按本人决定移除；首发未闭环，main、push/tag、上传与公开发布均未执行。
