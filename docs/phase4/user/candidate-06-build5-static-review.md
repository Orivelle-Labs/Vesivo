# Candidate-06 build5：非作者实际静态核对与安装绑定核对

C 对 Root 签名封装的 candidate-06 最终 DMG 执行一次静态核对，首次通过，范围内 0 个未关闭阻塞。使用固定源 `fbfdfae1e7cbea59214407cfd5b3566f7caa5e94` 的原严格检查器及正常 macOS 工具权限；核对 DMG 摘要与签名后只读挂载，最后卸载。未安装、执行内部 App/Node/CLI/Codex、重签或重新封装，未读取凭据、数据库或备份数据文件，也未修改 Keychain、信任及系统设置。candidate-05 的记录保持原样，没有重跑旧包。

绑定来源为 source `fbfdfae1e7cbea59214407cfd5b3566f7caa5e94`、tree `ddf4ec0d29a0b222ad5cbf57210df724138853b2`、artifact receipt SHA `4b0263abcefbd8b986cb2f55e0def18eedb286a22cfc6f4d05a916ee766e1a7e`。实际核对摘要：

| 项目 | SHA-256 |
| --- | --- |
| Native | `eb7e180d668b4a711cb3a85f316742a5559a21fa76cb8e735b399693251b768b` |
| 内嵌/独立 manifest | `91fe4692bb062207bfa61be294e0912a3705468c0594ac89aba0f925119957fe` |
| 最终 DMG | `ed0d07e44e1b5af4162d3b44fa85fe6d2b10dca2a1404d2259f400573861ef19` |
| Guide | `2cbb94873a8f8d71d34763b41345d2e8c39acb2759e2e9fd8907354874ba5980` |
| Notices | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

DMG 内 App 由 inspectApp 默认严格路径核对：外层 App、Node、CLI 三个真实签名，以及 DMG 签名均通过且 errors 为空；实际嵌入证书精确匹配既定 SHA-256/SHA-1 pin。Node 仅有 allow-jit，App/CLI/DMG 无额外 entitlement；前三者保持 Hardened Runtime。完整 34 文件/16 目录、27 项资源等于封存清单，候选目录 App 与 DMG 内 App 的 inventory 相等。18 份 worker 逐字对照固定 Git 源；检查器、相关配置和 Guide 也与固定 Git 对照。

卷根部精确为 App、固定指向 `/Applications` 的链接及三份说明，说明摘要匹配。Info.plist 为 1.0.0/build5、`app.vesivo.client`，架构 arm64，最低 15.0 仅为声明，不证明 macOS15 实测。Guide 与固定源相同；Notices 匹配既定摘要，本次没有重新作许可证法律结论。原始 artifact 与 DMG 在检查结束前再次核对摘要未变。只读挂载一次、卸载一次，detach 返回 0，挂载点设备号确认回到父文件系统。

一次实际执行于 `2026-11-25T12:33:34.267Z` 至 `2026-11-25T12:33:35.779Z`，原始收据 SHA `18d138e5113d6d843225dbe44b23021a26c3930f12b00c6e9230aff442715106`。执行脚本、首输出与完整相对文件/worker 摘要列在 `evidence/phase4/ui/candidate-06-independent-static.json`；没有重复工程回归或原 13 个破坏副本测试。

随后只读核对 Root 的 `reviewed-build5-binding.json`，SHA `6c4d47bb8187c9433c4744ef55c238b2a30fc9a6bc6f66ba16393d68d7943cfc`。其中 source/tree/build/artifact/native/manifest/DMG 与本次实物收据一致；prepared、inventory、正常退出收据的摘要仍与已审 build3 冷备截点一致，当前受控 ledger 摘要与新 binding 一致。仅提取该固定 build3 实例的 Codex detection/login/inspection 三计数，均为 0；正常退出收据记录原生/worker 已收敛，C 没有重新查询进程或读取备份数据库。prepared 中数据库一致标志是 Root 原观察，不是本次重新查库结果。

私有 `install-build5.mjs` 当前 SHA 仍为已审 `54af6089ce7b5b2408d9bb8c0e37057007e651c5aa618cba9cf034c3d6dd57d6`；原参数增量审查见 `build5-installer-parameter-review.md`。本次只补具体 binding 的安全元数据核对，未执行安装脚本、访问实际旧 App 或替代其执行时的冷备、进程归零、严格 stage 检查及原子替换门。实际升级仍是 build3→build5，沿用原冷备；build4 从未安装。该固定实例的三计数和正常退出记录不是全机 SDK 进程清单，也不授权新的认证或模型调用。

Root artifact 状态仍为 `self_signed_sealed_acceptance_pending`、未 Apple 公证、未公开发布。Gatekeeper exit3 是 Root 原观察，C 未重跑。C 独立于签名封装作者，但曾贡献产品 GUI/模型错误处理，本记录不是对自身源码的独立审查。静态与 binding 核对不替代 GUI、真实账号/模型、干净用户、安装升级、生命周期或最低系统验收，不直接提升这些矩阵项。
