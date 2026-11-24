# B 对主发行工具的独立审查

2026-11-24，审查人 `upgrade_connection_agent_B`，非作者。固定初审 `bb683d9f72da2a6cb4f8de6f14926d2ece6fcb21` 的 `tools/phase4/{integrity,release,acceptance}.mjs` 与 `test/phase4/release/`，没有修改主工作树文件。按主授权在主集成树运行10项新增离线用例，10/10通过，失败/取消/跳过0。未执行 build、签名、Apple、公证、Keychain、安装、GUI 或真实服务。

最新有限复核：`5eab0037a109ac3a6f4b6c20271c98e7224945cf` 关闭B-R-01/02，后续 `bd16d9431164eeac626ea2e16cadbc2fda06f481` 关闭新增B-R-03；当前所审发行工具源码范围未关闭阻塞0。真实签名、公证、最终分发字节和原生验收仍未由本审查证明。

## 必要发现

|编号|问题与实际影响|初审状态|
|---|---|---|
|B-R-01|`sourceUnchanged` 只检查部分路径，漏掉实际构建输入 vite.config.ts、index.html、tsconfig.json、tools/phase2/prepare-assets.mjs、tools/phase3/prepare-assets.mjs。run创建后这些输入改变仍可通过来源检查，候选的完整构建来源未锁住|待主修复完整构建输入绑定及漂移拒绝回归|
|B-R-02|`poll-dmg` 完成staple/validate后未立即记录最终DMG摘要；`seal`重新计算当时字节，但没有与装订完成截点比较。最终容器中的应用只校文件/签名，没有在复制/封装后验证其票据；DMG根指南/安装说明仅核名字|待主封存post-staple摘要并在seal前后拒绝变化，验证最终容器内app票据和预期附属文件字节|

B-R-02并不声称观察到实际Apple装订或复制故障。本轮未获证书且未执行公证；这是代码中尚缺的最终字节/票据关联检查，不能借早前源app的验证证明后续复制的最终容器。

## 已核对且未见其他确定阻塞的边界

官方下载archive/原始binary锁先检查，嵌套Node与CLI各自明确Developer ID/Team/证书指纹/时间戳/Hardened Runtime及独立entitlements；最终资源摘要生成后编译内manifest，再只签外app，未使用递归`--deep`签名。上游锁和发行hash含义没有混写；编译manifest、源码/版本/补充指南摘要及精确资源集合有独立比较。

Apple submit之前持久化`submission_unknown`意图，丢失结果时既有submission阻止盲目重传；poll精确核对ID、Accepted、archive SHA和issue-free log后才staple/validate。失败保留首失败/日志，没有静默跳过签名或将计划当发行。脚本不导入/导出证书、不改默认Keychain、全局Xcode、系统保护、外部Codex或用户安装目录。

`seal` 的状态明确为`apple_sealed_acceptance_pending`、`readyForPublicDistribution:false`，脚本直接声明不能证明干净用户、真实API/Codex、Keychain升级、macOS15、sleep或独立最终验收；phase4 gate保留这些真实类别和必要项。纯JSON bookkeeping仍须实际拥有收据，不能独立证明Apple/macOS/账号事实。缺失的notices.mjs已由主明确交C实现，初审不把该缺失略过，最终集成须另核对。

## A 图标窄增量（另行固定）

A请求对 `dc7fb7c9c68a45993df26a235ee7b16befb1cfbe` 只读复核。SVG仅既有5节点几何、墨蓝/背景色，无外部引用；脚本调用项目既有Tauri CLI、项目内stage/TMPDIR，原icon.png未改。独立检查新PNG头为1024×1024，ICNS magic正确、声明长度与实际33862字节一致；Tauri仅图标配置改变，Codex实现/沙箱未变。没有重新生成、视觉或原生运行声明；该窄源码增量未见阻塞，最终bundle仍由主构建核对。

历史初审状态为主发行工具上述2项未关闭；关闭依据如下，不借A/C先前范围结论替代。

## 5eab003 有限修复复核

- **B-R-01关闭**：`assertSourceUnchanged` 对记录的完整Git提交执行全树diff，并要求当前status为空。构建输出在忽略目录；实际构建入口和旧资产准备脚本不再靠手写漏项pathspec。独立目标用例使用项目内真实临时Git仓库，逐一修改vite/index/tsconfig/phase2 prepare/phase3 prepare与新增未跟踪输入，均拒绝。
- **B-R-02关闭**：提交原件保持原始摘要不变；Accepted后每次明确恢复均从同一原件新建独立装订attempt。DMG副本staple/validate后立即记录post-staple SHA，seal前与全部只读检查/卸载后再次严格比较，并将同一摘要写最终收据。源app、最终DMG及最终容器内app分别validate票据；根指南/安装说明按已保存摘要验证。
- **相关app票据准入**：A发现的`Contents/CodeResources`仅以明确ticketSha256精确准入，必须是普通非执行文件；pre/post app集合须严格只增加这一个票据，所有旧字节/执行位完全不变。签名原件与装订副本分开，失败副本保留，下一明确恢复不沿用未知副本。A继续拥有票据细节的独立检查；B仅复核这些新代码关联，不声称实际Apple行为已经运行。
- **中断与记录**：状态写入采用唯一pending文件再原子rename，step日志使用唯一名称且不覆盖；首失败、已提交原件及未知attempt保留。未知upload仍不得盲重传。

独立命令为 `node --test --test-name-pattern='complete source tree|app stapling|frozen post-staple' test/phase4/release/*.test.mjs`。三个目标用例全部通过，失败0；Node另外报告一个没有匹配用例的acceptance测试文件包装，总计4个runner条目，**不称4个实际新增用例**。未重跑原10项、未执行Apple/签名/Keychain/GUI。notices.mjs仍由C按明确分工实现，待其固定来源核对。

## 构建路径隐私增量与 B-R-03

主在首个工程包发现编译路径和1428开发URL字符串后保留首包，固定 `9bac2b3` / `efcdd7d` 新增单个encoded Rust remap参数、只供发行使用的devUrl/beforeDevCommand空值overlay，以及原生二进制中当前构建根/开发端口字符串拒绝。B独立源审该窄范围并运行两个目标回归2/2，验证含空格/末斜杠路径及继承Rust旗标拒绝、普通开发配置保持；这不等于已经观察新工程包无这些字符串。

**B-R-03**：新helper初稿使用`{...developerEnv(root),...source}`，重新覆盖本应强制的项目缓存和offline值。B用纯对象复现，传入项目外CARGO_HOME/TARGET和offline=false后，返回的确仍是项目外路径/false。没有执行任何使用该环境的真实构建或项目外写入。

固定 `bd16d9431164eeac626ea2e16cadbc2fda06f481` 后，developerEnv先展开指定source再强制项目CARGO_HOME/TARGET/OFFLINE，releaseBuildEnvironment只调用该函数。B独立窄源审、新增目标1/1及原对象复现重放均通过：项目缓存/offline=true不能被继承值覆盖，原单个remap参数仍正确。该发现关闭；原2例不重跑，Rust/worker/业务未变化。新工程副本另按其最终字节独立核对，旧首包结果不沿用为隐私修复已验证。
