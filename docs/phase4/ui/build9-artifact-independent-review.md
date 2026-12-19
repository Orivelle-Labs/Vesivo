# build9 / candidate-10 非作者实际静态包审

C 从干净工作树的固定源 `40788b719f3e75ba85bb5f4095c6271fc309539e` 建立独立 fix 分支，对 Root 封存的最终 DMG 执行一次实际静态检查，首次通过，范围内0个未关闭实质问题。检查采用正常 macOS 工具权限及原严格 helper，临时目录位于 C 项目内。只读挂载1次、卸载1次，不自动打开；没有执行目标 App、随包 Node/CLI、SDK 或任何真实服务，也没有操作 Applications、用户数据、Keychain item、签名链或信任设置。

实际绑定 source `40788b719f3e75ba85bb5f4095c6271fc309539e`、tree `b09220c5dae377a54bf01c9fce5a839af1c0af92`。最终 artifact receipt SHA为 `4c57c59993cd720cbe8a8264c26f3b53e8ef46a8a194fe7211f053ee5b9001df`，实物摘要如下：

| 项目 | SHA-256 |
| --- | --- |
| Native | `6f84bafe08208ada44fcd0404166a4f0583bd505b83f695864154356a98bb1ec` |
| 内嵌/独立 manifest | `28da274119bc7829c39378342a2e10bdd93e0c81b2af5bda566b8c61ff9f9ec6` |
| 最终 DMG | `f05f54a474c75277e775b154d9f4bbb1f6ca52fbbc9920625b7f2d8836883644` |
| Guide | `5391220aa14e50da17de7207b87a74242f63ed65cc80aefc366d7b11e70151e4` |
| THIRD-PARTY-NOTICES | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

Main、Node、CLI、DMG四个实际签名均由原严格路径验证通过，errors为空。实际嵌入证书匹配既定 SHA-256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`、SHA-1 `1792602f2178cc07189c060407dca3cfde703e79` 和 subject `Vesivo Code Signing`；没有导入证书或添加信任。Main/Node/CLI 保持 Hardened Runtime，Node 仅有 allow-jit，其他三个签名无额外 entitlement。helper SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与冻结 Git 相同，未放宽策略。

完整34文件/16目录与最终 artifact 清单精确一致；27运行资源由可信 manifest 核对，18份 worker 逐字对照冻结 Git。候选目录 App 与 DMG 内 App 的文件/目录 inventory 相等。helper使用的配置、来源锁、entitlements 与 Guide 也先与冻结 Git 对照。Info.plist 为1.0.0/build9、`app.vesivo.client`，架构 arm64，最低15.0是声明，未证明 macOS15 实测。

卷根精确包含 App、固定指向 `/Applications` 的安装链接和三份说明。指南在 App 内、卷根与冻结 Git 字节相等；Notices 匹配既定通知摘要，通知生成器及锁与已审 build8 源相同，本次未重跑生成器或作新的法律判断。全部相对路径与精确 inventory 中未见额外数据库、密钥/凭据容器、日志或测试数据文件/目录；这不是对可执行文件嵌入内容的取证扫描。没有将 Root 私有 artifact、验收原件或数据目录加入分发卷。

唯一一次实际执行为 `2026-11-26T05:42:38.800Z` 至 `2026-11-26T05:42:40.322Z`，检查结束前再次确认 artifact 与 DMG 摘要未变。detach退出码0，挂载点设备号确认已回到父文件系统。原始收据 SHA `893fdc6f49bd1e181600b0ce9336307c4b13e744e742374925b60aea94812552`；脚本 SHA `8c5e45cc4abfca2e8d25dea6b238384c1bac194338c2599d983e5c5d1442af8c`。首输出、实际签名、完整文件及 worker 映射见 `evidence/phase4/ui/candidate-10-independent-static.json`。旧候选、工程/破坏副本测试及其他矩阵项没有重跑。

artifact仍为 `self_signed_sealed_acceptance_pending`、`readyForPublicDistribution:false`，未 Apple 公证、未公开发布。Gatekeeper exit3拒绝和临时签名链清理是 Root 原 artifact 观察，C未重跑 Gatekeeper 或管理签名链。C 是签名封装的非作者，但曾贡献当前 UI/helper/指南，本记录不是对这些自身代码或文案的独立源审；其中 www 官网说明由C编写，其既有B审阅另存，不计为C独立文案审查。本次不证明实际 GUI、Keychain item 值往返、首次本人连接、模型/工具、安装升级、生命周期、干净用户/真实分发或 Gatekeeper 放行，也不自动提升相关矩阵；后续现场操作须另有自身证据。
