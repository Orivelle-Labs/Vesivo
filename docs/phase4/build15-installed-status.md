# build15 安装与本地验证结果

2026-11-27。1.0.0/build15 已签封、独立核对、安装并完成本地无活动验证，应用已正常退出。“检查已保存密钥读取”按钮及说明已在实际设置窗口中可见，**没有点击或取回模型密钥**。API钥匙串读取超时的根因与Codex受管偏好同步问题仍未解决，真实模型工具闭环仍未通过。本轮恢复、身份、凭据检查、模型、工具及业务写入新增0；累计模型5/8、未知冻结57833、飞书12/12、身份22/22保持。

冻结源 `2e32847330581bd42d6d8e3eda9da1e0ad8ae539`、tree `9ec00b5645df365e9038868ba048fe50d849e6b2`。最终DMG `.local/phase4-self-signed/candidate-16/Vesivo-1.0.0-build15-arm64-self-signed.dmg`，SHA256 `02e282d3b29a01137670e66d10b11fb5645a735aeaf0314023d8e289e8f95deb`；Native `5b81e5d35a54fa6c902810086ad921200c02024e4c447f50879aa35d04bcb595`，manifest `44a8415548ec8218cb5869335b08b602c746913ad1f56e6adf03a94fcbf7ff73`，artifact.json `86db6c629457819390a68811c1848ee7ff4d1d9df54936dde03b0cdb8168e917`。首次元数据提交的无关JSON排版在构建前已清理，旧冻结记录保留；实际产物只绑定本段最终来源。

新增入口仅复用生产凭据读取原语，不进入模型HTTP；定向停止、预取消、同一期限、真实作业lease及结果栅栏经离线目标与B非作者源审核对。Native12唯一目标（9新/3旧、4批）、UI11唯一目标（9新/2旧）通过，context窄重验不重复计数，typecheck来源界限保持。B审固定组合源码，A的Native作者身份不作为自己的独立实现审查。见[源码结果](local-api-credential-check-source-status.md)及[源码复核](upgrade/local-api-credential-check-source-review.md)。

新候选locked/offline构建、签后Node/V8/SQLite和CLI固定版本smoke通过，新增CLI版本进程仅单列构建检查。专用身份继续留在Downloads，私钥不入Git；项目临时签名链清理和清理后严格验证通过。A独立核Root封包，一次只读挂载、4strict、双pin/用途/最小entitlements、34文件/16目录及27资源/18worker与冻结来源匹配，finally卸载、本次挂载0。Guide/Notices摘要保持。没有Apple公证，Gatekeeper仍实际exit3拒绝，未改默认链、信任或隔离。见[产物复核](native/build15-artifact-independent-review.md)。

升级按[本地范围](build15-local-upgrade-plan.md)执行。原14已关闭、受控数据与完整冷备字节核对后，B对最终5算子及绑定作有限技术预检0问题，预检不代本人授权。最终DMG只读挂载复制唯一stage并严格核对，旧14 App原子保留至 `.local/phase4-acceptance/owned-build15-upgrade/installed-build14.app` 后替换目标，finally卸载。普通Native环境显式使用原受控数据，子程序保持既有owned profiles，无额外父sandbox或宿主配置回退。

Root实际About为“Vesivo Version 1.0.0 (15)”，启动Native/worker各1；界面暂停/off、策略0、历史6任务取消及1记忆保持。设置显示已保存API元数据和新按钮/说明，只观察未保存/测试/连接/启用。正常CmdQ后 `2026-11-26T17:13:20.442Z` 按本轮Native PID/worker进程组及安装路径核自有0，主App退出码未知，没有退出后AX查询，也未全面盘点系统弹窗。实际托盘和本人睡眠未做；14已有且未受影响的单实例/关窗/二进制恢复不冒称15新验收。

三库33表中32表逐行精确，Native7表及其它设置保持，仅settings revision增长；身份仍unverified、OAuth complete，任务6项取消、策略及全部9读取许可撤销、群暂停、paused/off保持。新完整冷备79项路径/类型/字节/链接目标一致，6处权限收紧、2固定vendor链接不跟随，源在复制期间不变，未重开备份库。自有不透明认证文件的库存哈希/复制不等于经钥匙串接口读回密钥。A只对Root保存算子、结果与一次内存行比较作有限非作者复核，GUI/OS/库存现场归Root；见[保存材料复核](native/build15-installed-runtime-review.md)。

最后实际API仍为[build13](build13-api-real-result.md)首回合60047ms `model_auth_credential_vault_call_timeout`，工具/二回合/写入0；57833未知冻结不是确认实耗，不退款或记为已知0。Codex最后实际11为`managed_preferences_sync`失败，15无新检测/登录/推理。当前3个模型余额不足以完成API/Codex各两个全新回合，未用额度不是重试许可。[单次本机凭据核对计划](build15-single-local-credential-check-plan.md)仍待本人批准，不增加模型额度。

全新用户和真实分发来源/默认保护首开、首次连接、完整凭据/当前代表性0.3升级、无兼容SDK环境API、完整生命周期与真实睡眠等缺口保持。最低15声明保持，15实测按本人决定移除；首发尚未闭环，main、push/tag、上传与公开发布均未执行。
