# build10 / candidate-11 非作者实际静态包审

C 从干净工作树的冻结源 `132f4ed2227d5adf04cdd11e36028cf77f2648ab` 建立独立 fix 分支，对 Root 最终封存 DMG 做了一次实际静态检查，首次通过，本范围内0个未关闭实质问题。采用正常 macOS 工具权限和原严格 helper，只读挂载1次、卸载1次、不自动打开；没有启动目标 App、随包 Node/CLI、SDK 或真实服务，也没有访问 Applications、用户数据、Keychain item、签名链或信任设置。

来源为 source `132f4ed2227d5adf04cdd11e36028cf77f2648ab`、tree `3b99adc0e99ef2b3d974e47fca9b9c1a24b4574b`，artifact receipt SHA `28ea8bb916310e67f2af48633c0a40cc68e96fe02618a1fc72e83a3ec415b5ce`。实际摘要如下：

| 项目 | SHA-256 |
| --- | --- |
| Native | `7da7537854f4a08ee56b9fd57d9effad4d69007dc98263ea0a4d51f05f23a57a` |
| 内嵌/独立 manifest | `9472c7222bdf51f59ca1c27c7d405a6906c8b31e7b0c062722a731bc011d60e5` |
| 最终 DMG | `d46cf23fb3eb577dbfa4e83d86fb8fef81cd639c71cce6d7a6da7e1bcef0efdd` |
| Guide | `5391220aa14e50da17de7207b87a74242f63ed65cc80aefc366d7b11e70151e4` |
| THIRD-PARTY-NOTICES | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

Main、Node、CLI、DMG 四个实际签名通过原严格验证，errors均为空。实际嵌入证书匹配配置中的 SHA-256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`、SHA-1 `1792602f2178cc07189c060407dca3cfde703e79` 及 subject `Vesivo Code Signing`。Main/Node/CLI 保持 Hardened Runtime；仅 Node 有 allow-jit，其余三个无额外 entitlement。helper SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与冻结 Git 字节相同；未导入证书、添加信任、重签或修改包。

完整34文件/16目录与封存清单精确一致，27运行资源由可信 manifest 核对，18份 worker 逐字对照冻结 Git，包含 API unknown-halt 后的 runtime。候选目录 App 与 DMG 内 App 的文件/目录 inventory 相等。helper使用的配置、来源锁、entitlements 和 Guide 均先与冻结 Git 对照。Info.plist 为1.0.0/build10、app.vesivo.client；实际静态架构为 arm64，最低15.0仍只是声明，未证明 macOS15 实测。

卷根精确为 App、指向 `/Applications` 的安装链接及三份说明；指南在 App 内、卷根与冻结 Git 字节相同，Notices匹配既定通知摘要。本次未重跑通知生成器或作新的法律判断。精确 inventory 中未见额外数据库、凭据/密钥容器、日志或测试数据文件/目录；这不是对可执行文件嵌入内容的取证扫描，也未将私有 artifact 收据或验收目录纳入分发卷。

实际检查为 `2026-11-26T07:11:18.100Z` 至 `2026-11-26T07:11:19.623Z`，结束前重新确认 artifact 与 DMG 摘要未变。detach退出码0，挂载点设备号确认已回到父文件系统。原始收据 SHA `a6d6715ab1dc2859e4f4cc7d58e233fc4f7e3da249d60b15849b11f46838f489`，脚本 SHA `a888baa826fe1cf69872baa28f785fc02d06ae7a8ccf280e5f1883382442a5ef`；完整静态映射及首次输出摘要见 `evidence/phase4/ui/candidate-11-independent-static.json`。旧包、破坏副本测试、GUI/工程测试及其它矩阵均未重跑。

artifact仍为 self_signed_sealed_acceptance_pending、readyForPublicDistribution:false，未 Apple 公证、未公开发布。Gatekeeper exit3拒绝及临时签名链清理是 Root 原 artifact 的观察，C未重复 Gatekeeper 或管理签名链。C 是 Root 签名封装的非作者，但曾贡献 UI/helper/指南；本记录不是对这些自身内容的独立源审。新增 API unknown-halt / Native 固定分类的源码审查各有单独记录，本静态检查不证明它们已真实运行，更不解释原 Codex 首失败原因（仍未知）。不提升 GUI、Keychain值往返、首次连接、真实模型/工具、安装升级、生命周期、干净用户/分发或默认 Gatekeeper 放行等未完成项。
