# A 对升级/首次连接切片的独立复核

2026-11-24，非作者 A 只读审 B 固定 `2804b3f`（产品实现 `93899d8`），后补核 `2282bee` 的单行合成 fixture 规范化；五个产品文件未变。范围是 client 启动事务、Agent savepoint/完成步骤恢复、构造失败 owner 释放、messages schema0→1/未来拒绝，以及对应8个新增用例。未读取真实库或凭据，未启动真实服务或 GUI。

结论：该固定源码和合成验证范围未发现未关闭阻塞，不能扩为真实签名安装/新用户验收。

|检查|拥有依据与结论|
|---|---|
|完整 product 启动事务|ClientDatabase deferStartup 持有 Immediate 事务，ClientService 在连接、tool及Agent初始化完成后才commit；失败关闭时rollback并释放自己token的owner。无初始化网络、凭据访问、计时调度|
|嵌套恢复|Agent迁移和历史已证明本机完成步骤各自用命名savepoint，能独立使用或并入外层事务；失败不发布部分calls/operations/task恢复|
|消息版本|检查未来版本先于chmod、WAL和DDL；历史0原地标记为1，表/游标/UUID/accepted/verified/unknown保持，sending中断才按原规则变unknown|
|许可、账本与删除|源码没有修改授权或外部动作算法；代表升级数据比较绑定、会话/读取额度、政策、任务、模型调用、工具/消息操作、记忆/来源墓碑、请求墓碑的存储行，保留已用及未知冻结；暂停/接管/取消不复活|
|首次连接|生产 Provisioner/ConnectionDriver/ClientService 配合内存安全存储/CLI替身：同一created attempt重启后只恢复本机保存，不重新begin/poll创建；Secret只入安全存储和stdin，启动不取凭据|
|中断|自有Node子进程在未提交startup时SIGKILL，SQLite回滚并由受控stale-owner恢复；不是制造真实账号/消息未知|

A 在自己的项目临时目录实际独立运行B这8例，8/8通过，失败/取消/跳过0。随后 B 将代表 fixture 的 `oauthState` 从非规范 `connected` 改为合法 `complete`；A读审该一行并在 `2282bee` 定向重跑此例1/1通过。子集不累加为9例，不复跑已有268项。命令/日志摘要见本目录相应 [engineering.json](../../../evidence/phase4/native/engineering.json) 的 `independentBackendReview`。

这不验证最终Developer ID包、真实Keychain ACL、实际0.3.0安装覆盖、真实新用户/组织、macOS15或sleep/wake。官方共享登录未清理、历史未知冻结未改。
