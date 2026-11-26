# build9 安装后限定独立审阅

A 对 Root 安装、备份、启动操作器和指定十份保存 JSON 做非作者只读审阅，限定范围内 0 实质问题。冻结源码为 `40788b719f3e75ba85bb5f4095c6271fc309539e`，树 `b09220c5dae377a54bf01c9fce5a839af1c0af92`；本分支只增加本说明与公开收据，不改生产代码或冻结产物。

|绑定|SHA-256|
|---|---|
|Native|`6f84bafe08208ada44fcd0404166a4f0583bd505b83f695864154356a98bb1ec`|
|资源 manifest|`28da274119bc7829c39378342a2e10bdd93e0c81b2af5bda566b8c61ff9f9ec6`|
|DMG|`f05f54a474c75277e775b154d9f4bbb1f6ca52fbbc9920625b7f2d8836883644`|

安装器 `74fc52…`、备份比较器 `982401…`、启动器 `d12999…` 摘要吻合。安装前已核 build9/旧 build8 标签、旧 Native pin、冷备、固定正常退出及 ledger 来源；保留旧 App 的同盘 rename、stage 严格清单校验和 mount finally 路径保持。stage 替换失败会尝试还原旧 App；替换后的收据或 detach 失败只报错并保留旧 App，不代表自动降级。启动器使用已批专用数据目录、完整正常 HOME 环境和无额外父 sandbox，计划未新增 getter、连接、授权、身份或模型动作。

A 在 Node 内存独立逐库逐表比较保存的 before/after：3 库 33 表、schema user_version 和表集合一致，32 表全行严格相同；settings 键集合、行形状和其余完整行相同，仅 revision 非递减改变。暂停、代理关闭、历史模型调用 1 次、未知冻结 11200 和任务 1 条保留；结果及文件摘要与 Root comparison/prepared 一致。没有输出行、私有数据库键后缀、账号标识或配置值，也未打开 live SQLite/Vault/profile。JSON 快照不证明 DDL/index/trigger 保持。

安装和 GUI/OS 事实归 Root 现场观察：保存绑定与同一源码/三摘要一致，Native/worker 各 1，spawn、父进程及进程组关系一致；Root 看到版本 9、暂停/代理关闭、取消任务 1、记忆 1 和 API 配置元数据。该区间无 getter、连接/归档/恢复/授权或模型操作；API 元数据不证明密钥读取或凭据往返。正常 CmdQ 的 OS 查询 exit0、自有进程 0，App 退出码明确 unknown/null，退出后无 App AX 读取。保存 mount 收据记录 attach 成功、detach exit0、观察时已卸载；A 未做新 OS/挂载操作。

本审阅结束于下一获批真实流程之前，未证明真实授权路线、Keychain 弹窗、真实模型、干净用户、完整凭据升级、完整 lifecycle、菜单或睡眠唤醒。A 未执行操作器、App、SDK、PS、数据库、Keychain、网络或已有测试。首次 REPL 调用因闲置重置而未执行代码，随后仅重建 Node 读取环境，不是产品/现场失败或测试复跑。保存输入、操作器摘要、观察归属和边界详见 `evidence/phase4/native/build9-installed-runtime-review.json`。

两个审阅初稿写入并输出摘要后，A 清理 REPL 变量时误引用未定义变量；随后只复核和补记本审阅文件，没有重跑快照比较、测试或现场操作。
