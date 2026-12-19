# 清理后原严格验证器复核：独立源审

2026-11-25，A 非作者窄审主固定 `3fa33828f3efb61310f70201c153e1253a5c94e5`，0 未关闭阻塞。不重复行为测试，不读取材料，不将主在正常 macOS 工具权限下的实际核验写成 A 独立实证。

新增段在临时 Keychain transaction 完成且 `cleanupVerified` 成立后运行。probe 再经原 `verifySignature`；candidate 再经原 `inspectApp` 验全部资源、文件/目录、来源与签名，并逐项比较清理前冻结的 `appFiles`，随后重验 DMG 签名和最终摘要。检查结果先保存到独立 post-cleanup JSON，失败进入原 `failed/firstFailure` 路径；只有最后 `assertSourceUnchanged` 通过才写成功 probe/artifact 收据。

独立逐字比较确认 `integrity.mjs`、其中 `verifySignature` 与 `inspectApp`、临时链管理器相对既有固定基线未变。没有采用新 C/wrapper、embedded-policy 或额外容错；原证书用途/指纹、完整签名与精确字节规则保留。新结果字段 `verificationAfterCleanup` 只记录实际复核，并不改变 acceptance pending、公开分发或真实 6/7/8 的门槛。

此前沙盒 trust 服务错误、未采用研究和首失败保留；正常 macOS 工具权限属于正确执行环境，不需要修改 trust/default Keychain。已排除的诊断方向不用于跳过原错误。源码与未变函数摘要见[固定收据](../../../evidence/phase4/native/independent-post-cleanup-strict.json)。A 本轮只有源审，没有签名、Keychain、目标执行、挂载或真实服务操作。
