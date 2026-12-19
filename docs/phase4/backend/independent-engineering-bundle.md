# B 对最终工程副本的独立只读核对

2026-11-24，审查人 `upgrade_connection_agent_B`，非构建/打包作者。检查主 worktree `vesivo-phase4-release` 的 `.local/phase4-engineering/remapped/Vesivo.app`，对应同目录 `bundle-inspection.json`，记录源码 `4c971a71bb5a25cbbbe90b08802a84557f9dff4c`。本记录是**未正式签名工程副本**的静态对应关系，不能作为可分发正式候选或实际启动验收。

## 最终字节与源码

|内容|B独立结果|
|---|---|
|精确清单|33常规文件、27运行资源；根/app/资源目录无符号链接，文件无hardlink/特殊文件/额外空目录，只有主程序/Node/CLI三个声明执行入口|
|原生程序SHA-256|`e266df478dc725181d63f5cb2a63b58fd801a9471b41a05d24f16430c6408c1b`|
|资源manifest SHA-256|`ed90eeac90bea778d1effb6bb14d20f96463b1fdcef150659b6ca1f6189858ed`；逐字节内嵌于新native|
|资源协议|仍为schema2/phase3的原始上游工程资源；没有把它冒称schema3已签发行环境通过|
|worker/配置来源|18份worker源及3份来源/config与所记录Git提交逐字节摘要一致；原始Node/CLI摘要仍匹配原始上游锁|
|补充文件|guide/icns与拥有源码提交对应；通知3142504字节、SHA-256 `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` 与修复后的通知收据一致|
|版本和平台|Info.plist为1.0.0/build1、`app.vesivo.client`、最低声明15.0、无LSEnvironment；独立解析Mach-O为arm64，LC_BUILD_VERSION最低15.0.0，只有系统dylib，无rpath|
|隐私/开发配置|新native不含当前构建root、`/Users/`、`localhost:1428`或`127.0.0.1:1428`标记|
|正式签名边界|主native没有CMS签名槽；没有验证Developer ID、公证或票据。Node/CLI保留原始上游字节中的签名，不等于本轮Vesivo正式签名|

核对由宿主工具读取字节完成，没有启动Vesivo或随包Node/CLI/Codex，没有访问真实工作库、Keychain、模型或飞书。没有依赖作者checker的一句passed：B独立枚举并哈希全清单，对照Git对象/拥有收据，解析Mach-O加载命令并检查上述实际标记。

## 首包保留及必要重建的区别

首包 `.local/phase4-engineering/Vesivo.app` 保留，原native SHA为 `fa2d17dbeabbe2a52da6c5b96095a926115047b71c07bd5311ba94ccb1ab625d`。B独立看到它仍含当前构建根、`/Users/`和localhost1428；没有覆盖旧摘要或把旧首包写成隐私修复后字节。

新旧实际文件/执行位比较只有 `Contents/MacOS/vesivo` 变化，其他32文件全部相同，包括Node、CLI、18 worker、manifest、guide、notices、icns。因此主先前包内worker3/3子集沿同字节来源保留，B不再次执行，也不把它加到完整Node计数。新增构建配置/环境检查及B-R-03独立关闭依据见 [发行工具审查](independent-review-release.md)；通知元数据绑定的独立关闭见 [通知审查](independent-review-notices.md)。

当前所审源码/未签名工程字节范围未关闭阻塞0。该结论不关闭Developer ID/Apple公证、最终DMG/真实下载隔离、干净用户首次连接、真实API/Codex、签名安装升级/Keychain、macOS15实际运行、sleep/wake或正式main收口；本次没有新真实调用。公开证据见 `evidence/phase4/backend/independent-engineering-bundle.json`。
