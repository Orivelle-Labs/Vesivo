# 升级与首次连接实现检查

2026-11-24，B 在独立 `feature/vesivo-phase4-upgrade` / `.worktrees/vesivo-phase4-upgrade` 实施；公共基线 `6d21ad0`，代码与测试提交 `93899d8`。没有读取第三阶段私有库或凭据，未调用真实飞书、模型、Codex、Apple 或 Keychain。

## 确定问题与修复

四项失败回归先在旧实现实际复现，0/4；原始日志保留于本 worktree `.local/phase4-test/startup-before.log`。

|问题|原影响|修复|
|---|---|---|
|messages.sqlite 无版本拒绝|未来 schema 仍运行 DDL 和 sending→unknown 恢复写|在任何数据库写之前检查版本；历史 0.3.0 的 user_version0 原地升级为1，未来 >1 拒绝|
|client 启动多语句无事务|后续恢复语句失败时，先前 DDL 与 user_version1→2 已落盘|DDL、恢复与版本在一个 startup 事务内|
|agent 启动多语句无事务|损坏任务 JSON 等后续失败留下先前 DDL、call/operation 状态更改|migrate 与旧本机完成步骤恢复各用精确 savepoint，可独立运行并加入外层事务|
|ClientService 构造失败未释放 owner|agent/tool 初始化失败后留下当前活进程 owner，无法正常重试|整个共享 client/agent/tool 初始化串为一个事务，成功才 commit；失败 rollback、关闭 DB 并释放自有 owner|

未修改工具路由、授权、发送/邀请、预算预留或未知结果核对算法。启动仍不读凭据、不联网、不推理、不自动发现/读取会话。既有连接重新标为待核对；暂停、接管、代理关闭、已用及冻结额度保持。

## 验证与准确边界

实际运行受影响既有 state/client/provisioning/agent/tool 回归与当时7个新增用例，共268/268，失败/取消/跳过0。其后增加真实自有 Node 子进程在 startup 未提交时 SIGKILL 的合成恢复例；最终新增集合8/8通过，不将重叠子集相加。命令、源码和日志摘要见 [engineering.json](../../../evidence/phase4/backend/engineering.json)。

新增8项分别覆盖未来消息 schema、client DDL/版本失败回滚、消息 DDL/版本失败回滚、agent 失败回滚、完整 product 构造失败/owner释放/修复后重开、自有子进程中途中断/SQLite回滚/有界陈旧owner恢复、代表性0.3.0状态升级与两次重启、实际生产 Provisioner/ConnectionDriver/ClientService 的同一 created attempt 恢复。

代表性数据包含完整账号绑定/configInstance、仅含安全引用的连接配置、会话/许可/读取额度、paused/cancelled/completed/unknown任务、accepted/verified/unknown消息及工具账本、消息游标、持久 UUID、已用token/未知冻结、记忆删除与来源墓碑、请求墓碑。比较存储行保持，不给旧未来动作新批准、不退还额度、不复活取消任务、不重放发送/邀请。原有 schema 不作无用途迁移；client2、native4 保持，消息仅增加 schema1 协议标记。

首次连接使用真实生产路径、项目内合成凭据存储和固定返回的替身，不启动官方 CLI。首次本地保存失败后重启不自动访问凭据；用户恢复时复用同一 attempt/created 结果，只重试本机保存，不再 begin/poll 远端创建。合成 Secret 只进替身安全存储和 CLI stdin，不进 snapshot、argv 或普通配置。该例不证明真实新用户/组织开通或签名后 Keychain 访问通过。

首轮代表性fixture有一次测试构造错误（operation缺少status，5/6通过），修正fixture后通过；不是生产升级失败。此处不隐去该调试截点，也不把替身当真实平台证据。

后续源码自查仅把代表性fixture的OAuth状态从非正式的connected改为生产枚举complete；产品文件未变，受影响代表升级例另行1/1通过（`.local/phase4-test/representative-fixture-correction.log`）。前述268/8分别保留其原执行截点，不把追加子集累加。

## 安装升级与恢复仍须真实验收

本轮未安装/运行最终 Developer ID 签名公证应用，未在 macOS15、干净真实用户或实际 Keychain 验证。既有非活动API密钥、Codex配置和临时未签名→正式签名的凭据访问由 A/主在批准环境验证；B未导出/复制/删除任何凭据。证书暂缓及最低系统/真实首次连接的缺口不由本报告关闭。

手动覆盖升级前应完全退出 Vesivo，再为规范数据目录作完整备份；不将开发隔离目录自动导入普通用户。失败保留原数据并停止，先恢复同一连接准备或核对已有unknown结果，不能通过清空账本/额度、重置Secret或补发消息恢复。需要回退时使用匹配旧应用的升级前备份；不承诺旧0.3.0程序直接打开升级后数据库安全。Keychain保持本机原服务与归属，不以明文导出修复访问。

此文件为作者实现记录，尚待 A 的独立交叉审查，不冒称非作者验收。
