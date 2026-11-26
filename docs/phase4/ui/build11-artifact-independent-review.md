# build11 / candidate-12 非作者实际静态包审

C 从干净工作树的冻结源 `8457df840b5483b4ed8786fa781dbbeb0e2900c5` 建立独立 fix 分支，对 Root 最终封存 DMG 做一次实际静态检查，首次通过，本范围内0个未关闭实质问题。沿用上一候选的原严格 helper 与正常 macOS 工具权限，仅更新候选、冻结源、摘要和版本参数；只读挂载1次、卸载1次、不自动打开。未启动目标 App、随包 Node/CLI、SDK 或服务，未操作 Applications、用户数据、Keychain item、签名链或信任设置。

实际来源为 source `8457df840b5483b4ed8786fa781dbbeb0e2900c5`、tree `8d3f9d5bf82756b0a5c4f6a3d912e9c505e6d2a1`，artifact receipt SHA `5b3ae5b65c19765102a58439a63c7b6cb99da44ba0c45b7513fb9aba1454947f`。

| 项目 | SHA-256 |
| --- | --- |
| Native | `2134fbd19df4c4ee5ff047227ef9e22773c1597d4f9fd61b100aff30982e3819` |
| 内嵌/独立 manifest | `a0931a4dc65a3c002812e9ed6a000e1a9c94619a0b6942b8b1a1dd59490e54a8` |
| 最终 DMG | `9374e866447ce8c48e21b620eb388a49718d717ffb1f6b2c4b17a9d829e3a4a4` |
| Guide | `5391220aa14e50da17de7207b87a74242f63ed65cc80aefc366d7b11e70151e4` |
| THIRD-PARTY-NOTICES | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

Main、Node、CLI、DMG四个实际签名均通过原严格路径，errors为空。实际嵌入证书匹配固定配置 SHA-256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`、SHA-1 `1792602f2178cc07189c060407dca3cfde703e79` 和 subject `Vesivo Code Signing`；Main/Node/CLI 保持 Hardened Runtime，仅 Node 有 allow-jit，其余三个无额外 entitlement。helper SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与冻结 Git 相同；没有导入证书、改变信任、移除隔离属性、重签或改包。

34文件/16目录与最终封存清单精确一致，27运行资源由可信 manifest 核对，18份 worker 源码逐字对照冻结 Git。DMG 内 App 与候选目录 App 的文件/目录 inventory相等；helper使用的配置、来源锁、entitlements、Guide也先对照冻结 Git。Info.plist 为1.0.0/build11、app.vesivo.client，实际静态架构 arm64；最低15.0仅是声明，不证明 macOS15 实测。

卷根精确为 App、指向 `/Applications` 的安装链接及三份说明。App内、卷根指南与冻结 Git 相等，Notices与既定已审摘要相同，未重跑生成器或作新的法律判断。精确 inventory 中未见额外数据库、凭据/密钥容器、日志或测试数据文件/目录，未将私有收据或验收目录纳入分发卷；这不是对二进制嵌入内容的取证扫描。

唯一实际执行为 `2026-11-26T08:24:17.896Z` 至 `2026-11-26T08:24:19.610Z`，结束前再次确认 artifact / DMG 摘要未变；detach退出码0，设备号确认已回到父文件系统。原始收据 SHA `07a8b84facc00b2cf5a091bcce50af6dcd33b7c2438dab995de003e0cfaac4c9`、脚本 SHA `df380309873a63f20a7dc95b78000e4788a376ba6b3fb4fc13d92fa63801b006`。首输出与完整签名/文件/worker映射见 `evidence/phase4/ui/candidate-12-independent-static.json`；旧候选、破坏副本、工程测试和其它矩阵均未重复执行。

artifact仍为 self_signed_sealed_acceptance_pending、readyForPublicDistribution:false，未 Apple 公证、未公开发布。Gatekeeper exit3拒绝和临时链清理仅引用 Root artifact 的原观察，C未重跑 Gatekeeper 或管理签名链。C 为签封产物非作者，但曾贡献 UI/helper/指南，本记录不冒充这些自身内容的独立源审。本次新增启动细分类已有单独非作者源审；静态包检查不证明新诊断已真实触发，原 config_load 失败原因仍未知。不提升 GUI、Keychain值往返、首次连接、真实模型/工具、安装升级、生命周期、干净用户/分发或默认 Gatekeeper 放行等验收结论。
