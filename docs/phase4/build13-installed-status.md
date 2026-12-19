# build13 安装与本地验证结果

2026-11-26。1.0.0/build13 已完成同证书签封、独立产物核对、12→13安装及本地数据验证。随后按本人批准847提案实测：首API回合60047ms后以 model_auth_credential_vault_call_timeout 失败，工具/第二回合/外部写入0；累计模型5/8、未知冻结57833，飞书12/12、身份22/22。全部6任务取消、策略及9许可撤销、群暂停、全局暂停/代理关闭并正常退出，自有进程0。仍未证明钥匙串访问已修复或真实模型成功。

冻结源 `a3a5414f6eea7b91171b1ff335f480d89d5db18b`，tree `55c43912c9e22a8012379394776b1391a732b140`。DMG `.local/phase4-self-signed/candidate-14/Vesivo-1.0.0-build13-arm64-self-signed.dmg`，SHA-256 `0c712127509dfcdd78707b7e8fd145f79330de5780f1533e310fcfff1fe6a1a2`；Native `2998cdcb6f6079f04c51297aa102e6261629d78b096c9a7e5d93eb4c689a4209`，manifest `1c33ce0aab986b5ae4d21f1ce2d74bae51354d4f8284ed7c29c8a3f14fa1c5ca`。

新增15句固定Native auth词汇：5个Rust阶段各区分timeout/job_failure，Vault返回点另分4个已知系统错误类别与other。新内部get_for_inference仍只执行一次读取，普通get/model.test文案保持；精确桥将类别转换成固定诊断码和普通提示，拒绝近似文字与外来diagnostic字段。阶段仅说明Rust经过调用点，不能证明系统接收、具体等待层或死锁，更不能追溯旧generic失败。原权限、机器策略、沙箱、60秒共享期限、单实际作业lease、迟到密钥清零、HTTP前守卫、预算与无自动重试保持。

最终7个唯一Native目标和29项必要Node桥接检查通过，均为合成/本机fixture。中间修订的纯2项结果不叠加；误选Codex namespace的0test结果保留并排除，只修正该目标后验证1/1；Node首次元数据解析预期TAP而实际spec，原输出保留后解析为29/29，没有重跑。A是Native作者，B对本次新增Native与Root桥delta作非作者审查，未关闭实质问题0，不冒称重审B自己的旧桥/Runtime。见[实现与验证](native/api-credential-diagnostics.md)、[独立增量审查](upgrade/api-credential-stage-independent-review.md)。

签封继续使用Downloads内Vesivo专用材料，私钥不进Git。Root临时签名钥匙串清理后原严格验证通过；A独立核Root签封产物，一次只读挂载，卷内34文件/16目录、27资源/18worker与冻结源绑定一致，4严格签名、证书双pin、最小entitlements及相同Guide/Notices通过，finally卸载并确认本次挂载0。A的Native实现作者身份不作为自身代码独立审查，该部分由B承担。没有Apple公证，Gatekeeper仍exit3拒绝，未变更系统信任或移除隔离。见[新产物审查](native/build13-artifact-independent-review.md)。

安装前固定绑定新产物、已关闭real-02完整冷备、旧Native和账本。Root首内联生成器漏改数字版本，在生成installer前失败；随后B又发现输出收据两处仍为12，在安装前拦下，最终v2仅修正这两处为13。原脚本、首失败及校正记录保留，错误版本算子均未执行。B对最终绑定、v2、前像与启动器有限审查0实质问题后才安装，旧build12 App以原子rename保留为专用目录内installed-build12.app，临时安装挂载已卸载，未移除quarantine属性。见[绑定审查](upgrade/build13-local-upgrade-binding-review.md)。

受控启动使用原专用数据目录、普通Native环境及既有子程序专用profile，没有额外父sandbox。观察到Native/worker各1且父/进程组关系一致；About面板实际显示“Vesivo Version 1.0.0 (13)”，概览全局暂停、启用代理入口不可用、策略0、5条历史均取消、记忆1，身份未恢复。没有点击连接、模型配置保存/测试或代理启用。首次CUA绑定因闲置kernel重置没有执行，重试仅绑定已启动受控实例，没有默认数据目录启动。正常CmdQ后按本实例PID/worker进程组/安装路径核自有进程0，退出码未知，未作退出后AX查询。

3库33表中32表逐行精确相同，仅client/settings的启动身份由verified变unverified、固定恢复提示和revision非递减；Native7表、完整账号/配置、历史调用/任务/上下文/消息/记忆及预算保持。模型4、冻结46165、5任务取消、policy停用撤销、全部8grant撤销、受控群暂停保持。新冷备79项、6权限收紧、2固定vendor链接不跟随，路径/类型/字节/目标一致，未重新打开备份数据库。库存哈希/复制包含自有不透明认证文件字节，不等于经凭据接口取回、解析或展示密钥。A非作者复核Root算子与保存材料0实质问题；GUI/OS为Root观察，A未重做现场。见[本地验证](../../evidence/phase4/build13-local-upgrade.json)与[A保存材料复核](native/build13-installed-runtime-review.md)。

随后在同一已安装13、暂停/off/全撤销数据上补做窗口子项：第二次二进制启动112ms以exit0返回，原Native/worker各1且PID保持；CmdW后CUA报告noWindowsAvailable，OS核原进程仍各1；再次启动同一二进制128ms以exit0恢复原窗口，进程未增生。恢复后仍暂停、0策略、5取消和记忆1，再正常Q、自有进程0，主App退出码未知。3库33表仅revision非递减，其余32表及其它设置精确，模型4/冻结46165/全撤销保持；新79项冷备字节一致，6权限收紧、2链接不跟随。B非作者复核保存材料无未关闭问题，未重做现场。见[窗口子项](../../evidence/phase4/build13-window-lifecycle.json)和[B有限审查](upgrade/build13-window-lifecycle-review.md)。

实际菜单栏图标恢复与真实睡眠仍未执行；界面工具没有提供本次可操作的系统菜单栏表面，未启动SystemUIServer或ControlCenter，也不把重复二进制恢复记作托盘点击。已向本人询问下轮手动检查是否方便，尚未开始该交接。整项生命周期未通过，旧12/7子项不提升。SDK调用0只归特定算子/已控操作序列，没有对全部宿主SDK作额外OS总查询；签封时官方CLI版本smoke另属构建检查。

[build12实测及后续单次失败](build12-installed-status.md)原记录、各代账本及完整冷备均保留。其最后一次60061ms失败新增11769未知冻结，累计46165（11200＋11440＋11756＋11769）；未知冻结不记实耗、不退款。本人所述app.vesivo.client.[hash]仅符合SystemVault service形态，实际hash/字段/程序/按钮及OS根因仍未确定。C对固定f327的build12公共映射另作有限独立复核，未混入13或打开私有runtime。

[847具体API增量提案](build13-next-api-acceptance-plan.md)已获本人批准并执行，原提案字节保持。首失败后整个测试结束，未用第二回合不构成重试许可。新增11668未知冻结，累计57833（11200＋11440＋11756＋11769＋11668），完整服务用量未知。3库33表21表精确、12表预期变化，Native与历史数据保持；79项新冷备保留。另发现关注期限未落库、Root预检漏查的执行偏差，读取与策略期限有界，终态已全部撤销。来源、有限独立复核和系统提示报告尚未收到的边界见[本轮完整结果](build13-api-real-result.md)。

两模型真实工具往返、干净真实用户与分发来源、此前未配置Vesivo的首次连接、完整凭据与代表性0.3升级、无兼容固定SDK环境下API、完整生命周期与本人真实睡眠等缺口仍在；Codex最后实际build11卡managed_preferences_sync，13没有新增动作。最低15声明保持，15实测按本人决定移除。[当前矩阵](../../evidence/phase4/acceptance.json)不标记完整首发完成，不进行main收口、push/tag、上传或公开发布。
