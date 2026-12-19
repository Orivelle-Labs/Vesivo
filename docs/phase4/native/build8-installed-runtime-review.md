# build8 安装后限定独立审阅

A 对 Root 的安装操作器、指定保存收据与 before/after JSON 做了非作者只读审阅，限定范围内 0 剩余实质问题。冻结源码为 `176ccd04bd3d0eca0bb870308a39c190fba057ce`，树 `67ebf74460433312471be1945235c543838b9fad`；本分支只增加本说明和公开收据，不改变生产代码或冻结产物。

|绑定|SHA-256|
|---|---|
|Native|`9c92ecc0c264fe8686a6fd1ed806fc1e9a2f871f5fc01f3e793386097f30eb9e`|
|资源 manifest|`2fccee91b9a15a0ef93adefcddf58607b3c94e0654dfc254f3c3b30655bde6a0`|
|DMG|`e0137f7c4fd79c0f44894be63c1966290c605dc5bd48bdd21843aa6d66154025`|

安装前审查发现草稿 `184405…` 仍有 build7 校验和结果标签；Root 在执行前仅修正这四处为安装器 `5b1d533…`。草稿保留且未执行，这是一项源码审查发现，不是实际安装首失败。升级比较操作器相对 build7 仅改运行目录、备份名和旧 Native pin；安装器核止动、来源与冷备、唯一 stage 的完整校验，再同盘 rename 保留旧 App。stage 替换失败会尝试还原旧 App；替换后写收据或 detach 失败只报错并保留旧 App，不代表已自动降级。启动器 `8903229…` 固定已批数据目录、build8 Native 和完整正常 HOME 环境，不设置 CFFIXED_USER_HOME；其操作范围仅本地生命周期与手动 getter。

A 在内存独立逐库逐表比较保存的快照：3 库 33 表、schema user_version 和表集合一致，32 表全行相同；settings 的键集合与其余完整行相同，仅 revision 增加，revision 行的其他字段也相同。暂停、代理关闭、历史模型调用 1 次、未知冻结 11200 和任务 1 条保留。比较结果及摘要与 Root 保存的 comparison 一致。快照不包含 DDL/index/trigger 证明；未打开 live SQLite、备份数据库、Vault 或实时 profile，未输出行、私有数据库键后缀、账号标识或配置值。

安装、启动及正常退出均为 Root 的现场观察：保存记录指向相同来源/三摘要，Native 与 worker 各 1、父进程和进程组关系一致；Root 在 GUI 看到版本 8、暂停/代理关闭、取消任务 1、记忆 1 和 API 配置元数据，仅手动 getter 1 次显示本进程无拒绝记录。没有恢复、归档或新授权动作；无记录不表示登录成功。Root 的 CmdQ 后 OS 查询返回 0 且自有进程 0，App 退出码明确未知，退出后未再读 App AX。另获准读取的 mount cleanup 收据记录 attach 成功、detach exit0、观察时已卸载；A 没有新挂载或 OS 查询。

API 元数据不证明已读取密钥或凭据往返，历史模型与冻结账本保留也不是新模型调用。此次不提升完整凭据升级、真实授权路线、Keychain 弹窗、干净用户、完整生命周期、菜单或睡眠唤醒验收；不能追回旧窗口目标。A 未执行操作器、App、SDK、PS、数据库、Keychain、网络或已有测试。所有保存输入与源码摘要、观察归属、首草稿更正和限制均见 `evidence/phase4/native/build8-installed-runtime-review.json`。
