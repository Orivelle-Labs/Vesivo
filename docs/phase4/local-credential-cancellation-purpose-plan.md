# 人工凭据核对与生产推理取消边界修复

2026-11-27。本人批准的build15单次本机核对已经执行一次并结束，GUI返回固定 `unconfirmed/stopped`，没有定向Stop点击或模型请求。正常退出和冷备在152552ms内完成，5模型/57833未知冻结、任务/许可/策略保持。仅新增各一条匹配的Native检查与worker `native.bump`审计及revision。许可已消费，源码修复不返还该许可，不自动再读。

A与Root只读定位到确定接线缺陷：Node `changed()`与`native.bump`产生snapshot；Native reader在state和RPC data送达等待方前调用 `Worker::update_credential_context`。该函数把paused、agent off、identity未verified、profile/DPoP等生产资格失效全部交给 `cancel_all`，同时递增人工检查所绑定的共享generation。因此人工检查自身合法审计就足以令其Stopped。此前合成audit只返回ok，未经过实际snapshot回调，漏测了该路径。此源码结论不证明本次OS调用进入/返回、系统提示或旧API超时根因。

最小改动限Native：人工检查使用独立取消generation；原生产Codex取消、生产generation和活动推理取消拆为仅生产用途方法。`cancel_all`继续覆盖两域，Worker普通生产资格失效snapshot仅取消生产域，sleeping为true或缺失仍fail closed取消两域。所有原生产资格条件与`model_allowed`不删不放宽；显式pause/维护/配置保存删除、tray pause、真实sleep、quit、worker stop/EOF继续全取消。lease、绝对期限、指纹、预取消有界记录、密钥清零、闭集回包与无HTTP边界保持。不改GUI、数据、授权、预算或宿主配置，不通过启用代理/恢复身份凑过。

实施从develop `796876867e972cc69874d203d5764961ea272224` 的固定产品字节开始。A拥有 `src-tauri/src/agent_model.rs`、`src-tauri/src/worker.rs` 及最少必要Native测试接线；确需改lib时仅限共用真实测试路径，不改变已有控制入口。Root保留实际结果/账本归属，非作者审查由其他人负责，A不自盖独立实现章。

先让当前实际Worker snapshot处理路径在人工检查audit期间接收state及RPC snapshot（包括同revision），断言paused/off/unverified时应完成一次MockVault读取并返回可读，当前应红为Stopped/0读；随后窄修同目标转绿。生产取消代际与活动模型仍须受原失格条件取消；sleep/缺失sleep字段、显式全取消、stop/EOF仍取消人工检查。若提取帧分派，实际reader必须调用同一函数，测试不得另抄取消条件。使用内存Vault/合成帧，不运行Node/SDK/App、系统Keychain或网络。

只复验受取消代际改动影响的原本机检查及生产凭据取消/期限目标，不重跑未变的UI/协议或整套旧测试。首红和后续失败原样保存，唯一目标不因重复执行叠加。达到最少离线条件后固定源码、完成非作者复核并显式no-ff合入develop，再另冻结候选。新的实际读取仍须对修复后的确切安装版取得本人明确许可；main和公开发布继续关闭。
