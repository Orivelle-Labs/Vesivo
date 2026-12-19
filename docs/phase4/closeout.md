# 第四阶段工程收口与首发缺口

2026-11-25 当前：本人已改用 Vesivo 专用自签名证书，真实 build2 App/DMG、安装及0.3.0升级证据已保留；Apple 公证不在当前要求内，macOS15实测由本人移除。build2 曾有1次 API auth 失败，11200未知冻结保留；Codex没有推理。此后本人要求所有外部程序独立配置与登录，build2已退出，不再沿用共享状态。

独立环境、原生约束、GUI登录、旧状态停用、清理和有界退出已集成，有定向离线/OS证据及交叉源审。**1.0.0/build3 已实际签名、从最终DMG安装并验证本机迁移**，冻结源为 `b87995868f50dfcf37f683c206fab62265d7546d`；封存于 `.local/phase4-self-signed/candidate-04/`，DMG SHA-256 为 `4bf5352877b0b85be48b29584c6dc1360f054f3cddcc93c523a681bab0347d0b`。非作者静态产物审查通过，33表迁移保持逻辑身份/任务/记忆/用量及11200冻结，仅撤销旧权限并要求独立重连；关窗驻留、显式第二实例复用和正常退出自有进程0通过。新候选尚未读取API密钥或登录/推理；菜单栏专用入口、真实sleep/wake与干净/新用户仍未关闭。

当前总表为 `evidence/phase4/acceptance.json`，旧表逐字保留于 `evidence/phase4/history/candidate-01-build2-acceptance.json`。目标尚未完成，未公开发布。两次构建驱动选择失败及一次比较脚本预期错误保留原证据；未调整产品签名权限、清库或重置冻结。当前App已退出。实现边界见 [ADR004](adr-004-external-runtime-isolation.md)，本机升级见 [新收据](../../evidence/phase4/build3-local-upgrade.json)，新的独立登录/实际调用范围见 [具体计划](build3-next-real-acceptance-plan.md)；旧4回合内已消耗1，下一步所需4回合会使累计到5，尚待本人明确新额度。build2实际结果见 [历史执行记录](candidate-01-real-execution.md)。

以下内容保留 **2026-11-24 工程截点**，其中Developer ID缺口、零真实调用、build1及当时develop位置仅对应该历史截点，不能代替上述当前状态。

2026-11-24。**工程实现和有界独立审查已就绪，首发目标尚未完成；没有正式签名公证DMG，也没有公开发布。** 本人已明确将Developer ID证书暂缓、作为缺口，仅使用本机测试；当前本机是Apple Silicon/macOS27.2.1。既有飞书桌面登录不替代首次Vesivo配置或新的真实调用许可。

## 来源与实际变更

从干净develop `5d3bda6c8fd355140cd0cd638fb6fd6eb3023a74` 创建总分支 `feature/vesivo-phase4-release`，worktree为 `.worktrees/vesivo-phase4-release`。公共ADR/契约 `6d21ad0` 后，A/B/C各自从同一基线在独立功能分支/worktree实施，主显式no-ff集成；未覆盖第三阶段原包、数据和任何旧worktree，未reset/stash/clean。

最终工程代码基线为 `4c971a71bb5a25cbbbe90b08802a84557f9dff4c`，Git tree `87d5d2afb31fe7f43293637fdec377c56f7a6c14`；其后只补总收据及独立审查/集成文档。下列是工程成果，不作为Apple或真实用户验收：

- schema3/phase4发行manifest：上游原始archive/binary锁保持；嵌套代码签名后再生成最终资源摘要并编译，外层签名不递归重签；历史schema1/2规则保留。精确文件/目录、执行位、symlink/逃逸、旁manifest与编译文本及有界读取均受检查。
- Developer ID/时间戳/Hardened Runtime/最小权限、Apple Accepted及无问题日志、装订、DMG、摘要封存工具。Node只给allow-jit，CLI/host空权限。提交原件保留，装订在新副本执行；app只增加精确的`Contents/CodeResources`，DMG装订后冻结摘要并在封存前后核对，最终容器内app票据和根指南也单独验证。脚本尚未执行真实签名/Apple服务。
- client/agent/native迁移事务、启动失败回滚/owner释放、未来消息schema拒绝；消息旧schema0原地标记1，client2/native4保持。许可、unknown、UUID、游标、记忆/删除墓碑、取消/暂停及已用冻结不重置，不重放消息/邀请。合成0.3.0状态及进程中断恢复有直接离线证据。
- 原设计与代理能力保持；补首次连接主按钮、版本/手动升级/本地使用恢复说明及原品牌Retina图标。模型两模式、授权、工具、配置指纹和Codex隔离边界保留。普通用户说明见`user/guide.md`。
- 逐包第三方通知：npm56、macOS Cargo307，630次通知引用（586包内文件＋44次补充引用/11份补文）；原始Cargo archive、manifest、作者/仓库及许可证文本绑定。缺失或篡改拒绝，不作法律结论。

## 最少验证与准确计数

|执行|实际结果与范围|
|---|---|
|完整Node回归|564/564，失败/取消/跳过0；包含原540、发行13、后端8、UI3。之后仅构建环境/配置与通知工具增量，分别3/3、6/6定向通过；不冒称单次完整573，也不累加重复子集|
|Rust最终源码|89通过、0失败、1原OS沙箱忽略，90唯一用例。该忽略项未在本轮重跑；Codex沙箱源未改，历史证据保留其原来源|
|三个历史严格gate|一期、二期、三期均通过，只拥有其历史冻结证据，不替代发行真实项|
|生产构建|锁定离线Tauri release profile、vue-tsc/Vite通过；显式`--no-sign`，没有开发服务器。发行overlay移除devUrl/beforeDevCommand，encoded路径映射不带本机构建路径；继承Cargo路径不能越过项目缓存/offline约束|
|最终工程包静态|33常规文件、27运行资源、18worker源、arm64、Info最低15.0及Mach-O minOS15.0；仅系统动态库，无额外目录、symlink、hardlink或测试环境。native无本机构建root、`/Users/`或开发1428文本；静态不证明启动/15实际运行|
|包内worker|第一工程包内相同Node/worker字节，在system-only PATH实际3/3，仅合成数据；最终包其他32文件完全相同，因此保留同字节来源，不重复执行或额外加3|
|独立审查|A审B升级及主签名/票据；B审A/C、主源码/通知/环境修复及最终工程副本。所有已发现工程源码问题已修复并非作者关闭，工程范围阻塞0；最终签名产物审查仍未运行|

首失败保留：B四项迁移基线失败、A受限loopback失败/坏迁移fixture、C首次浏览器EPERM、许可证来源查询/短声明错误及主两项测试fixture错误均在各自原收据/项目私有日志中保留，没有改写成通过。首个工程包保留原native `fa2d17dbeabbe2a52da6c5b96095a926115047b71c07bd5311ba94ccb1ab625d`，其构建机路径/开发配置文本问题由第二次必要构建修复。

## 工程产物与状态

本节应用是**未签名工程验证包，不可作为普通用户正式分发候选**，未启动其原生GUI。路径均相对总worktree：

|项|最终工程来源|
|---|---|
|工程app|`.local/phase4-engineering/remapped/Vesivo.app`|
|主程序SHA-256|`e266df478dc725181d63f5cb2a63b58fd801a9471b41a05d24f16430c6408c1b`|
|资源manifest SHA-256|`ed90eeac90bea778d1effb6bb14d20f96463b1fdcef150659b6ca1f6189858ed`（工程模式schema2/phase3，非伪造签名发行manifest）|
|THIRD-PARTY-NOTICES SHA-256|`7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4`，3,142,504字节|
|版本/架构/系统|1.0.0 / build1，arm64，最低声明15.0；编译/离线测试宿主27.2.1，未实测15|
|签名/Apple/DMG|主应用未使用本轮Developer ID签名，嵌套Node仍保留上游原始签名及权限，仅用于工程验证；无Apple提交、无Accepted/票据、无正式DMG，没有生成冒称release的unsigned压缩包|

完整清单、日志摘要和分项来源见`evidence/phase4/engineering.json`。公开证据不含真实账号ID、聊天正文、密钥、工作数据库或私有原件。所有实际飞书、模型、Codex登录、Keychain读写、Apple公证及正式安装操作均为0。未触碰历史63418冻结，未注销或重置共享登录。首轮A编译未显式指定TMPDIR，不能声称那次临时写入已全证明在项目内；后续均显式使用项目tmp/module/cache，不清理外部位置。没有全局依赖安装、Keychain/系统Xcode/安全策略变更。

## 仍必须关闭的首发缺口

1. 本人暂缓的Developer ID、Team和安全公证引用及对应实际许可；随后真实签名、Node/V8权限运行、Apple Accepted日志、app/DMG装订验证和最终摘要。
2. 最终签名DMG的真实受控分发/隔离来源、默认系统保护下干净macOS用户安装，以及此前未配置Vesivo的受控飞书用户首次GUI开通。已有桌面登录和既有恢复不替代它。
3. 本轮有界许可下的API独立服务与精确支持Codex真实生产只读工具回合、真实usage/未知记录及确认回收；不借第三阶段已关闭额度。
4. 真实0.3.0→最终签名候选安装升级及Keychain凭据归属；实际macOS15/Apple Silicon和较新系统生命周期、菜单/退出/单实例/自有进程收敛，以及本人正常sleep/wake的无活动/有界活动证据。
5. 非作者最终签名产物验收、全部必要门槛和本地main收口。工程develop集成不等于第四阶段完成；不另设第五阶段承接这些首发事项。

具体影响与最小计划见`real-acceptance-plan.md`；工具与命令见`development.md`。证书已明确暂缓，不重复请求同一许可。目标仍开放，第四阶段严格gate应当失败。公开push/tag/Release/分发渠道切换均未执行；待真实候选齐备后，才由本人对确切产物、摘要、发布正文和目标渠道作最后决定。

## 集成记录

源码/离线/生产构建和独立复核通过后，工程增量已显式no-ff合入本地develop：`aed63f15fa69ade02b8e9d3fe1a85f61436366c6`，双亲为原develop `5d3bda6c8fd355140cd0cd638fb6fd6eb3023a74` 和已审功能分支 `85ca70071b26086a91db9c2abab753bdfb9d7aa2`，合并树与功能分支完全相同。main仍为`69d0ec4a7a0497c2991d2905c489057f844a193b`，没有首发必要条件不合main。详见`evidence/phase4/integration.json`；其后的收据文档补记不改变代码或上述工程应用字节，也不等于首发完成或公开发布。
