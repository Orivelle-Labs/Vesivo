# candidate-01 非作者源码与产物核对

2026-11-25，A；实际只读核对主构建/签名的 candidate-01，冻结来源 `3fa33828f3efb61310f70201c153e1253a5c94e5`，0 未关闭问题。此项审查覆盖主发行源码与实际封存字节，不为 A 自己的原生实现自盖独立审查章；原生 pin-only 改动此前由 C 非作者审查。

|绑定对象|A 独立计算的 SHA-256|
|---|---|
|主程序|`f32f83ead113cb1d8f6cfecee327b4599a517e78fa1b3e855fcc8eb391573ed9`|
|manifest|`75c4062fa8c1745afb4693fdc39fe24e226f73b5c5bcea6db1a8d4556e7de9b4`|
|最终 DMG|`6e7851fce76b45fe994a02c80667d043b8c24a335f4e46e10f9b7e36d7238d64`|

实际 34 个普通单链接文件、完整目录和执行位逐项等于封存清单，无额外/链接/特殊文件。schema4/phase4/protocol2、编译内与磁盘 manifest、signer 四 pin、sourceCommit/sourceTree 均对应；27 项资源摘要通过，18 份 worker 源逐字匹配冻结 Git。两份上游锁还与第三阶段 `7640951` 的原字节相同，保留原始来源摘要；最终 Node/CLI 摘要独立记录，不混作上游原文件。

主程序包含该 manifest 及冻结的 release/来源锁/源清单锚点；arm64，Mach-O 最低构建版本 15.0.0，Info.plist 为 1.0.0/build2、原 bundle ID、15.0 声明，无 LSEnvironment。指南、原品牌图标与冻结源码一致，通知/指南摘要匹配封存。精确清单中无工作库、凭据文件或外部 Codex 程序；native 未见用户/工作树绝对路径、Vite 开发入口或私钥标记。保留代码中本机 Codex 的既定可选依赖边界。

在正常 macOS 工具权限下，A 完成当前 App 和 DMG 两目标的完整原严格签名检查，实际提取的公开叶证书两种指纹匹配固定身份；自签名、主体、CA:false、唯一 codeSigning EKU 和当前时效通过。另读取当前签名权限，main/CLI 为空字典，Node 仅 allow-jit，三个 Mach-O 的 Hardened Runtime 标志均存在。未启用新 verifier、改变 trust/Keychain 或省略规则。初次本地审查脚本在已完成 App 只读命令后因 stat API 笔误失败；保留首失败和公开输出，窄修后完成同一两目标，重叠操作不相加为覆盖数量。

主的清理后 App/DMG 报告与当前字节吻合；其只读挂载比较绑定同一 App 清单与最终 DMG 摘要。A 没有再次挂载，未把主的容器操作写成 A 独立执行；C 的 13 个实际正/负例也没有重复。

[三摘要绑定非作者收据](../../../evidence/phase4/native/candidate-01-independent-artifact.json) 仅将 independent_review 范围记 passed，产物仍 acceptance pending，公证 `performed:false`，未公开发布。A 没有启动候选 App、随包 Node/CLI 或外部 Codex，没有读取材料或候选 run 其他位置，没有 Keychain/信任写入、模型/飞书操作。本审查不证明干净安装、首次使用、signed_native GUI 启动、真实 6/7/8 或生命周期完成，也未独立重新构建 native。普通系统接受与签名校验分开，主的 Gatekeeper 观察在收据单独保留。
