# 当前签名23的非凭据升级补证

基线为 83e4cf979946cd88d609a462cbfa424043f0ec7b，工作分支 feature/vesivo-independent-upgrade。只补“保留的全合成0.3数据由当前签名23启动、再启动后保持”的证据；凭据真正可读性单列，本项不请求或执行钥匙串、模型、官方CLI账号、Codex、网络或主机配置动作。

已有证据保留，不重跑：

|来源|可保留的准确结论|
|---|---|
|evidence/phase4/candidate-01-upgrade.json 及 backend/candidate-01-upgrade-independent.json|0.3→签名build2的33表合成升级；已用7080、冻结6341、任务／操作／墓碑／UUID／游标保持。旧凭据往返仍只属于当时build2。|
|evidence/phase4/backend/engineering.json|原8项升级工程目标及首红保留。client、agent、message三份迁移核心源码与该收据哈希一致，不重复执行8项。|
|evidence/phase4/build23-api-result.json 及 native/build23-saved-runtime-review.json|22→23原子替换、数据字节保持和真实历史行保持。运行后的21表精确相同不等同纯启动32表精确相同。|

这些来源跨版本、跨数据目录，不能直接提升成同一0.3前像→当前23的重复启动通过。

已准备唯一副本 .local/independent-upgrade/run-01/data。源是 Root 保留的 upgrade-20261125/old-data-backup，先验证三份固定全合成元数据，再仅复制既有8文件，不跟随链接，不打开源SQLite，不读取同级probe或credential文件。原备份、旧包、旧首失败不变。只在副本以只读SQLite核对三库33表；首次准备通过，schema为client2/native4/messages0，7080已用与6341冻结保持，全局暂停、代理关闭、本人接管，无queued/running任务。未重建seed，未构造ClientService或启动外部程序。

Root完成其他隔离生命周期并正常退出后，最少执行顺序如下：

1. 确认当前已装23对应冻结源码 05b75c729ecb4d08ebafef2fa5536b05d5e9f99b、Native 66dca3f203f97bc1c3a50886255cfa7d392b8a5b6c5c27e09db34878035c6d29，只用上述副本作显式数据目录，以普通Native环境串行启动一次。GUI只浏览本地概览／会话页并正常Q；不点独立存储同意、恢复、模型保存／测试／凭据核对、读取或清除。Root记录实际版本、唯一Native/worker、数据绑定、正常退出及自有进程0；B不代做OS观察。
2. 退出后运行私有 fixture.mjs snapshot after-first，再运行 fixture.mjs compare first。复用既有 compareIndependentUpgradeSnapshots，并固定当前源码的重连说明。只允许messages0→1、revision单调和明确的legacy→reconnect-required安全迁移：旧connection/configInstance作为历史原样保留，旧许可和策略撤销、代理关闭。Native7表、原任务／调用／操作／记忆／墓碑、7080／6341及已用读取额度保持。
3. 对同一副本再启动23、仅浏览同样本地页、正常Q并确认自有进程0。运行 snapshot after-second、compare second，复用严格 compareUpgradeSnapshots；只准revision单调，其余33表内容和配置保持，不能重复安全迁移或复活任务。

私有工具为 .local/independent-upgrade/fixture.mjs，首次语法检查及一次副本准备均exit0；日志和被测源码摘要留在同目录。snapshot和compare都拒覆盖已有输出；未执行任何Native启动或旧工程测试。本工具只准备副本和核对保存行，不派发工作、不调用系统凭据API、进程查询或外部程序。Root启动后的结果仍待填写，当前不能记为实际23升级通过。

复制改变数据目录路径，因此本项不主张原Keychain service、ACL或访问能力连续。仅能验证数据库里的原凭据引用保持；快照携带的旧keychain对象也只是原fixture引用元数据。合成7080／6341不计入或改写真实用量、冻结和授权台账；凭据读写、真实服务、完整升级、干净用户、sleep/wake等结论不由本项补齐。
