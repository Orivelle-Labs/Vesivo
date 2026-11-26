# Candidate-07 build6：非作者实际静态包审与安装绑定源审

C 从干净工作树的固定源 `7bbc3afb243ba9adabf4ee963aef86a976e62b9d` 建立独立审阅分支，对 Root 签名封装的 candidate-07 最终 DMG 执行一次静态核对，首次通过，范围内 0 个未关闭阻塞。原严格检查器、build6 配置及验签临时文件均使用 C 项目工作树；Root 的封存文件只读。正常 macOS 工具权限下只读挂载一次，禁止自动打开，最后正常卸载；没有安装或执行 App、Node/CLI、SDK，没有登录、模型、凭据/数据库读取或 Keychain/信任修改。

实际绑定 source `7bbc3afb243ba9adabf4ee963aef86a976e62b9d`、tree `83d40f4af41581557e4c130883a02c5cec54f6b1`、artifact receipt SHA `2ef1eb6eed2e6c0fc37810185757df20f147676baecce2b3054f64c7dd024abb`：

| 项目 | SHA-256 |
| --- | --- |
| Native | `9f2b6e433adf99e92192bba9ff8f526fe94d0ddb5cca25eb535c2e640e7a6d16` |
| 内嵌/独立 manifest | `f4d7d681b75d258c98dd816810dac8104089498cb4d7a7e1777d9f60a1de0897` |
| 最终 DMG | `3d01c2c28fd6612143fb0c27f605660b5d6b55e7db86e452a7ecf8fe770c4844` |
| Guide | `2cbb94873a8f8d71d34763b41345d2e8c39acb2759e2e9fd8907354874ba5980` |
| Notices | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

DMG、内部 App、Node、CLI 四个实际签名均通过原严格路径，errors 均为空；实际嵌入证书精确匹配既定 SHA-256/SHA-1 pin。App/Node/CLI 保持 Hardened Runtime，Node 仅有 allow-jit，其余无额外 entitlement。检查器 SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与固定 Git 相同，未改签名策略。

完整 34 文件/16 目录、27 运行资源与封存清单一致，候选目录 App 与 DMG 内 App 的 inventory 相等。18 份 worker 字节逐份对照固定 Git，而非只信当前磁盘配置；检查器使用的配置、来源锁、entitlements 与 Guide 也先与固定 Git 对照。Info.plist 为 1.0.0/build6、`app.vesivo.client`，架构 arm64，最低系统 15.0 仅为声明，未证明 macOS15 实测。

卷根部精确为 `Vesivo.app`、固定指向 `/Applications` 的链接及三份说明。Guide 与固定源相等，Notices 匹配既定通知摘要；三份卷根说明摘要全部匹配。本次不重新作许可证法律结论。检查结束前确认 artifact 与最终 DMG 摘要未变；detach 返回 0，挂载点设备号确认已回到父文件系统。

唯一一次实际检查为 `2026-11-25T16:26:02.394Z` 至 `2026-11-25T16:26:03.924Z`，原始收据 SHA `cd00bbe98be8cea5d0e7bd2584db50b31b84653ab1557d5bfd29fd47d3c68556`；脚本 SHA `0eec18b323ced6e3f0f2537ba3283c75af26bf02d418294a579096221fe53fed`，与首输出、完整文件/worker 摘要映射保留在 `evidence/phase4/ui/candidate-07-independent-static.json`。旧候选、工程回归及破坏副本测试未重跑，旧记录没有修改。

Root artifact 仍为 `self_signed_sealed_acceptance_pending`、`readyForPublicDistribution:false`，未 Apple 公证、未公开发布。Gatekeeper exit3 拒绝与签名链清理是 Root 原收据观察，C 未重跑 Gatekeeper 或操作签名链。C 是签名封装的非作者，但曾贡献当前 GUI/模型错误处理，本记录不是对这些自身源码的独立审查。本次静态包审不证明 GUI、真实连接/模型、干净用户、实际安装升级、生命周期或最低系统验收；不自动提升相关矩阵项。

随后按 Root 明确移交追加一次安装器/绑定只读源审，0 个未关闭实质问题；没有重复上述静态检查、签名、挂载或测试。私有 `install-build6.mjs` SHA `7bc615de4d30bc62a507c262865d9c640fa052d939b1640e200b8707096aa649` 与已审 build5 脚本 `54af6089ce7b5b2408d9bb8c0e37057007e651c5aa618cba9cf034c3d6dd57d6` 经精确允许替换后逐字相同。差异仅为本次 run/candidate/版本、保留旧 build5 的路径，以及正常退出收据结构和固定 build5 实例计数字段适配。

原门禁保留：安装执行前要求自有 Native/worker 为 0、旧 Native 摘要匹配、冷备目录存在且非链接且 inventory 精确一致；以固定 artifact/manifest/native/DMG 绑定最终包。只读挂载、不自动打开，ditto 保留属性，不移除隔离属性；stage 的默认严格签名、精确文件清单与 Native 摘要通过后才同盘 rename 保留旧包，新包 rename 失败时尝试安全回滚。finally 只卸载本次挂载点并确认设备号，保留首异常，成功输出在 cleanup 后；没有认证、模型、配置清除或新归档调用。

新冷备操作器 `owned-build6-upgrade.mjs` SHA `6e6e6e3f7fda8b8453a284f2d4ce6eb8a17419ffb6e3e12cfb309cf778a2cb3d` 仅阅读源码。其 prepare 先要求旧包精确摘要、暂停/agent off 及自有进程收敛；完整字节/路径/type 比较只容许一处 `lark-config/update-state.json` 从源 0644 收紧为备份 0600，其他模式差异拒绝，并单独比较数据库内容。C 没有执行该操作器、读取 before/after 数据快照、实际数据库或备份数据文件。

具体 `reviewed-build6-binding.json` SHA `47b15eb77d4f313322accee3c20bc1aee6330ea7c01bac1d2b3a5844fc570afc` 的 source/tree/build/artifact/native/manifest/DMG 均与本次实际静态收据匹配。prepared SHA `e898e065280c99842e38a9f33beee1b6f2be75280197bb336d4dcd0767a8c230`、两份 inventory 摘要、正常退出收据和冻结 ledger SHA `1dd2c9d8a43dab59028b865d34b9845498c64c459ee78a1387c80a82c84df4a4` 均核对绑定。prepared 的 3DB/33 表、暂停、agent off、11200 未知冻结、1 条历史模型调用，以及字节/数据库一致标志，是 Root 原观察，不是 C 新查库结果。

正常退出结构收据明确普通 GUI Command-Q、之后只观察 OS 进程且不做 post-quit AX，记录自有进程为空及新增飞书流程/身份核对/模型调用均为 0。C 仅从受控 ledger 提取该固定 build5 实例的 Codex detection/login/inspection 三计数，均为 0；不把它称为全机 SDK 清单，没有自行查询进程。binding 保留本地归档重试尚未获准。安装器执行、安装时门禁、真实旧数据比较及后续生命周期仍由 Root 另行实际完成，本次源审与元数据核对不替代它们，也不授权恢复、归档、登录或模型调用。

本增量原始只读审阅输入 SHA `0142a3ecbd6106c57cd794e0b032731e22c99d13d0426810ff9d83259fe4d89e` 与安装器、冷备操作器、binding 及结构收据的相对路径/摘要列在同一公开 JSON；原来唯一一次静态执行收据保持不变。
