# build12 / candidate-13 非作者实际静态包审

C 从干净工作树的冻结源 `033df915cd588b8ceb777f0f5059d02c2db1036a` 建立独立 fix 分支，对 Root 最终封存 DMG 做一次实际静态检查，首次通过，本范围内0个未关闭实质问题。复用上一候选原严格流程，仅改候选、来源、摘要与build参数；正常macOS工具权限下只读挂载1次、卸载1次、不自动打开。未启动目标App、随包Node/CLI、SDK或服务，未操作Applications、真实用户数据、Keychain item、签名链或信任设置。

实际来源为source `033df915cd588b8ceb777f0f5059d02c2db1036a`、tree `4bf3279f5ae69af1059fe7cd54cc5b94d5384c30`，artifact receipt SHA `711993294b92bb98ee263e1ad38b4d2400f08e92b35ac25a9bb2c4aff050c2db`。

| 项目 | SHA-256 |
| --- | --- |
| Native | `89443856207bf6a006acaddb72b44b07f40f9afd5e8cc8d57e27faf9c97f4a20` |
| 内嵌/独立 manifest | `922354708cbdaef9469bc2d8139353ec4d6e1fa9658562e25f2ca5f5826dd7f1` |
| 最终 DMG | `6e06b16f108cd0dd3f3a3544d1b9eb778ee93913e661a47a615ad80c1e9a47e7` |
| Guide | `5391220aa14e50da17de7207b87a74242f63ed65cc80aefc366d7b11e70151e4` |
| THIRD-PARTY-NOTICES | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

Main、Node、CLI、DMG四个实际签名均通过原严格验证，errors为空。实际嵌入证书匹配固定配置 SHA-256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`、SHA-1 `1792602f2178cc07189c060407dca3cfde703e79` 及subject `Vesivo Code Signing`。Main/Node/CLI保持Hardened Runtime，仅Node有allow-jit，其余三个无额外entitlement。helper SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与冻结Git相同，未导入证书、改变信任、清除quarantine、重签或改包。

34文件/16目录与封存清单精确一致，27运行资源由可信manifest核对，18份worker逐字对照冻结Git；DMG内App与候选目录App的文件/目录inventory相等。helper使用的配置、来源锁、entitlements和Guide均先与冻结Git对照。Info.plist为1.0.0/build12、app.vesivo.client，静态架构arm64；最低15.0仅是声明，不证明macOS15实测。

卷根精确为App、指向 `/Applications` 的安装链接及三份说明。App内、卷根指南与冻结Git相等；Notices匹配既定已审摘要，本次未重跑生成器或作新的法律判断。精确inventory未见额外数据库、凭据/密钥容器、日志或测试数据文件/目录，没有将私有收据或验收目录带入分发卷；这不是对二进制嵌入内容的取证扫描。

唯一实际检查为 `2026-11-26T10:02:25.214Z` 至 `2026-11-26T10:02:26.786Z`，结束前再次确认artifact/DMG摘要未变；detach退出码0，设备号确认已回到父文件系统。原始收据 SHA `c1fbc45b91bd6cb9e4bb327eaeaf4fad4fc26ffc44f911473ec0b85d03b0b323`，脚本 SHA `fb3b013c5a3b6aae4911ef7917427b5e51f36d49af2f6970f8b807d350c1cc81`。首输出和完整签名/文件/worker映射见 `evidence/phase4/ui/candidate-13-independent-static.json`；旧候选、源测试、破坏副本测试及其它矩阵未重复执行。

artifact仍为self_signed_sealed_acceptance_pending、readyForPublicDistribution:false，未Apple公证、未公开发布。Gatekeeper exit3拒绝与临时链清理仅引用Root原artifact观察，C未重跑Gatekeeper或管理签名链。C为Root签封产物的非作者，曾贡献UI/helper/指南，本记录不替代这些自身内容的独立源审。API凭据deadline修复另有源码/合成证据，本静态检查不证明它已在签名App内运行，也不证明原61.519秒失败的原因。未提升GUI、真实Keychain值往返、首次连接、模型/工具、安装升级、生命周期、干净用户/分发或默认Gatekeeper放行等验收结论。
