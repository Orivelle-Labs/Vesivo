# 人工凭据核对取消用途：源码结果

2026-11-27。已修复并离线验证：人工检查自身的 `native.bump` 审计产生暂停/off/unverified snapshot 时，不再误取消该检查。人工检查使用独立取消代际；生产资格失效继续取消原生产推理，sleeping不是明确false时，以及显式暂停/维护/配置/退出/worker结束，仍取消两者。原资格谓词、model_allowed、租约、固定期限、指纹、cap256、迟到密钥清零和无HTTP边界保持。UI、schema和原生产推理/取钥助手未变。

A的完整实现区间 `fae6de1..b9733fd` 包含 `49a147b` 首红及实际reader共享入口，已纳入Root功能分支；C的[非作者复核](ui/local-credential-cancellation-purpose-review.md)无未关闭实质问题。Root按原摘要保存并检查作者收据及4份原始日志，合并后两源摘要一致，没有重跑已过测试。

首红的同一目标包含state、直接RPC、同revision state＋RPC、嵌套snapshot四种帧，全部Stopped/0 MockVault读；修复后全部Readable/恰1 MockVault读。最终13个唯一目标通过：4新、8既有人工检查、1既有生产凭据期限/取消。四次命令包含首红，帧变体和重叠首红不另算目标。实际reader与测试共享上下文更新和pending reply入口，补上旧替身审计漏掉的处理环节。精确来源、摘要及计数见[源码证据](../../evidence/phase4/local-credential-cancellation-purpose.json)。

这些是实际Rust处理器、合成帧和内存Vault的离线结果，未调用系统Keychain、SDK、App或网络。该源码截点的安装版为不含修复的build15；后续build16实际安装另见[当前安装记录](build16-installed-status.md)。此前唯一获准实读结果仍为 `unconfirmed/stopped`，许可已消费关闭；是否实际进入/返回OS或出现提示未知，不将源码因果当作旧API超时根因。新的真实核对必须对修复后的确切安装版另获本人许可。

后续build16按[候选计划](build16-candidate-plan.md)冻结、签封及同目标本地升级；本页保留上述源码阶段归属，当前安装结果单列。模型5/8、未知冻结57833、飞书12/12、身份22/22保持，API/Codex真实闭环、干净用户、完整0.3升级、tray/真实sleep及其它原首发缺口不提升。main与公开发布继续关闭。
