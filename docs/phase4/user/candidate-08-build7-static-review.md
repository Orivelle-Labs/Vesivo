# Candidate-08 build7：非作者实际静态包审与安装绑定源审

C 从固定源 `65e52fa27849c5a41f868d0679c17e2810169f53` 建立独立 fix 分支，对 Root 封存的 candidate-08/build7 最终 DMG 执行一次实际静态核对，首次通过，范围内0个未关闭实质问题。正常 macOS 工具权限下使用原严格检查器，只读挂载且不自动打开；检查器、配置与验签临时文件均在 C 项目树，Root 封存文件只读。C 未执行目标 App、随包 Node/CLI、SDK、安装器或捕获操作器，未读取实际 profile/数据库、凭据或全 ledger。

本次实物绑定 source `65e52fa27849c5a41f868d0679c17e2810169f53`、tree `6c9a5ec5349b805c956398011ad7483273aec087`、artifact receipt SHA `0efb1e4946ec9b24f9861319514aa057b9146ca55d88dd34494bc816aba8b174`：

| 项目 | SHA-256 |
| --- | --- |
| Native | `bd0f812afd7b60f97ae2fe5735040d0df052853cce325ccead8e1b52574c4ea4` |
| 内嵌/独立 manifest | `c3f5d8810084b5fb7e246d2ef64cc6506d8628b9a2c123a1afb59b9043c44e24` |
| 最终 DMG | `79836e33a7f1dff0aa183d3a4adc38ec2675e87957e62029ba45d091f0f182cb` |
| 新 Guide | `1c0385d3f025b9718e89e5509b5889886e68450bd1fb72fed259d8ccaae422ef` |
| Notices | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

App、Node、CLI 及 DMG 四个实际签名由原严格路径通过，errors 均为空；实际嵌入证书精确匹配既定 SHA-256/SHA-1 pin。App/Node/CLI 保持 Hardened Runtime，Node 仅有 allow-jit，其余无额外 entitlement。检查器 SHA `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2` 与固定 Git 相同，未改签名策略。

完整34文件/16目录、27运行资源精确等于封存清单，候选目录 App 与 DMG 内 App 的 inventory 相同。18份 worker 逐字对照固定 Git；检查器使用的配置、来源锁、entitlements 与指南也先与固定 Git 对照。Info.plist 为1.0.0/build7、`app.vesivo.client`，架构 arm64，最低15.0仅为声明。新指南在 App 内和卷根均匹配固定 Git；Notices 匹配既定摘要，本次不作新的许可证法律结论。卷根精确为 App、指向 `/Applications` 的链接与三份说明，说明摘要全部匹配。

唯一一次实际检查于 `2026-11-26T02:42:05.879Z` 至 `2026-11-26T02:42:07.480Z` 完成，结束前确认 artifact 与 DMG 摘要未变；只读挂载1次、卸载1次，detach退出码0且挂载点设备号确认回到父文件系统。原始收据 SHA `39c69048b4f4f8e2aaa039614bc6d48c7ee90f4836660ac5afb4162e9a54144e`，脚本 SHA `4ce3211fa083be4e70fb0e4b7dc08facaae8de5031d38b81c69f945c3de2a36b`；完整文件/worker 映射及首输出摘要见 `evidence/phase4/ui/candidate-08-independent-static.json`。旧候选、破坏副本和工程测试均未重跑。

此前一次只读安装器源审确认 `install-build7.mjs` SHA `80850029a17b876941b7df93d11a41efc9ff586cf04ffbd719b7a9d976c49c3d` 相对已审 build6 仅有明确 run/candidate/build/旧包路径及固定 build6 首失败正常退出收据结构适配；精确允许替换后其余字节相同。捕获操作器 SHA `89c5a71d58f5ff8f0309b6175f2f09850786a440afe48d1c4d3e575b60fef8c7` 仅改3个路径/旧 Native 参数。进程归零与旧 Native 复核、精确冷备 inventory、只读挂载、ditto 属性保留、严格 stage 签名及清单、同盘保留旧包与回滚、finally卸载及首异常保留门均保持；没有新认证、模型或数据清除调用。捕获器原有单一历史文件0644→备份0600的权限收紧仍要求字节/路径/type一致，不豁免其他差异。

具体 binding SHA `16447b9ed8015c1892cb463a69e04074ec85df13c9bd0adf54cd6838ca0524af` 的 source/tree/build/artifact/native/manifest/DMG/Guide 全部与本次实物相符。允许读取的 prepared SHA `db7276dbc2ba0836edbd4b51879a8f2092d08489bad84d8b29e1776210ad49fc`、备份 inventory SHA `4901f8d22327f39864277582961c0ec799c9441f6ad11b8d85dd858e90374d73`、原正常退出结构收据 SHA `d94e44535bea5b64b4dcc82ff2b1a4fcd3d595583bbf87f6b5195e94c5fd26e8` 精确匹配绑定。旧 Native 是已审 build6 的 `9f2b6e433adf99e92192bba9ff8f526fe94d0ddb5cca25eb535c2e640e7a6d16`。prepared 的3库33表、暂停/代理关、历史模型1及11200冻结、字节/数据库一致，是 Root 原观察，不是 C 新查库结果。

C 按明确边界没有读取或独立计算全 ledger；其摘要只作为 binding 提供的 `a2d6bf3abcb1054bbb29b0ba848a6c2638dd366081b684de4976978d474f833a` 保留。固定实例的 Codex 三计数门及该 ledger 摘要核对仅审源码，安装时仍须由操作器实际核验，不能写成 C 已验证全机 SDK 状态。允许读取的原退出结构表明该固定 build6 流程已取消；正常 GUI Cmd-Q 后，OS 进程清单查询（`/bin/ps`）退出码0、自有组0，未取得 App 自身退出码，退出后未作 AX。这些仍归 Root 原观察。源审原始收据 SHA `2d09ce41e4c56c6935a89054369331d7d82be603213a871d7fc582bee1024dc3` 与最终 binding 核对输入 SHA `39995e0eb560c4a1110e576ce345b7d56a8adef4c7ed759c303cfe6bce60ab66` 分别保留，执行时门禁不由本审替代。

Root artifact 仍为 `self_signed_sealed_acceptance_pending`、`readyForPublicDistribution:false`，未 Apple 公证、未公开发布；Gatekeeper exit3拒绝与签名链清理是 Root 原收据观察，C未重跑或修改信任。C 是签名封装和安装器的非作者，但曾贡献 GUI/模型错误处理及本次指南段落，本记录不是对自身源码或文案的独立审查。匿名探针、真实连接/模型、GUI、安装升级、生命周期、干净用户/分发及最低系统验收均不由此静态包审证明，也不自动提升矩阵。Root 随后的安装、GUI与数据比较由其单独记录，不作为 C亲验结果。
