# build16 本地升级范围

2026-11-27。沿既有同一 App、受控数据和专用证书升级许可，准备15→16。目标仅 `/Applications/Vesivo.app`，数据仅项目私有 `.local/phase4-acceptance/api-codex-data`；不导入默认数据或宿主 SDK 配置，不赋予新的真实密钥读取、OAuth或模型调用许可。

旧15 Native SHA256 `5b81e5d35a54fa6c902810086ad921200c02024e4c447f50879aa35d04bcb595`。前像是唯一获准的build15检查正常结束后的三库33表快照及完整79项冷备，位于私有 `owned-build15-credential-check-01`。已核当前源/冷备库存与关闭记录、5次模型/57833未知冻结、6取消任务、9撤销读取许可、暂停/off、unverified身份及complete OAuth保持；该实读许可已消费关闭。原前像/旧冷备不覆盖、不回滚或退款。若安装、数据或停机前像漂移，替换前停止。

新候选source `1281fcc84f903900fdcb7d5e9a28aac83bb02dc2`、tree `9c1955026ed24ffff6ce3516e6487ad87b52c581`，1.0.0/build16，candidate-17。最终DMG SHA256 `8bce917284f3d65fbfeac5ee7e268f9cbcc6c56d3f1239eb5087059cb29b0a0c`，Native `3c49d3a3aa94db80295509a00bfe0d4056d28f2937b544abda0e006603e32ad4`，manifest `1fe9616fb5cbc0e36f768917d9d7cd880ab6aa1b27a93647ff0ed3ed55585804`。修复有C非作者源码审查，封包须另经A有限非作者产物核对（A不独立验收自己的Native实现）。自签名、无Apple公证、Gatekeeper实际exit3拒绝保持，不改信任、默认链或隔离属性。

安装从这份DMG只读挂载复制到唯一stage App，核最终manifest及完整清单/严格签名，再重核停机、旧Native和live-data库存。原子保留旧15为 `.local/phase4-acceptance/owned-build16-upgrade/installed-build15.app`，然后替换；第二次rename失败且新App未进入/目标缺失时才恢复旧App。finally卸载并核本次挂载释放，保留首失败，不覆盖旧备份。

一次受控启动显式使用原数据与普通Native环境，子程序仍限Vesivo-owned profiles，不套额外父沙箱或恢复身份。仅观察About16、暂停/off、历史任务、保存模型元数据和人工核对入口/说明；**不点击密钥检查、固定测试、保存模型、连接、授权或代理启用**。随后正常CmdQ，以本轮PID、自有worker进程组及安装路径核收敛，不作可能重新打开App的退出后AX查询。tray及真实sleep不在本轮重复。

关闭后只读比较3库33表，32张非settings表逐行精确（含Native全部7表），settings仅允许revision非递减及既有连接的同语义序列化；任务、记忆、unknown/预算、撤销许可与暂停状态保持。再做完整冷备，链接不跟随，核路径/类型/字节/链接目标及权限不扩张，不重开备份库。hash/copy自有opaque认证字节不等于Keychain读取。

五份私有算子为 `owned-build16-upgrade.mjs`、`install-build16.mjs`、`launch-build16-lifecycle.mjs`、`observe-build16-normal-quit.mjs`、`backup-build16-local-checks.mjs`；执行前固定摘要与精确binding并取得非作者技术预检，预检不作为授权。生成器首轮仅因两处buildNumber误按一处检查而停止，未运行算子；保留准备失败后只修计数，最终五源摘要固定。

本轮新增凭据检查/飞书/身份/模型/工具/外部写入均0；累计模型5/8、未知冻结57833、飞书12/12、身份22/22保持。新CLI固定版本smoke仅1次构建检查。真实密钥可读、API/Codex闭环、干净用户、完整0.3凭据升级及其它原首发缺口保留。新的单次检查只在安装结果和绑定计划可审阅后另向本人请求；main、push/tag、上传和公开发布均关闭。
