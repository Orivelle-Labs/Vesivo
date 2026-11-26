# build10 安装后限定独立审阅

A 对 Root 的指定 12 份保存 JSON 和三个已审操作器做非作者材料审阅，限定范围 0 实质问题。审阅分支从 Root `6e59f8fceb905e3441fcec64c6ceacc6fd0bc0d1` 创建，仅增加本说明和公开收据。候选冻结源码为 `132f4ed2227d5adf04cdd11e36028cf77f2648ab`，树 `3b99adc0e99ef2b3d974e47fca9b9c1a24b4574b`，生产代码不变。

|绑定|SHA-256|
|---|---|
|Native|`7da7537854f4a08ee56b9fd57d9effad4d69007dc98263ea0a4d51f05f23a57a`|
|资源 manifest|`9472c7222bdf51f59ca1c27c7d405a6906c8b31e7b0c062722a731bc011d60e5`|
|DMG|`d46cf23fb3eb577dbfa4e83d86fb8fef81cd639c71cce6d7a6da7e1bcef0efdd`|

Node 内存比较确认 3 库 33 表、user_version 及表集合一致；32 表全行严格相同，包括历史恢复行。settings 仅有原 constructor 的 identityState verified→unverified、相应固定 reason 和非递减 revision，其他连接字段、设置键集合及完整行相同。旧模型调用 1、未知冻结 11200、两条取消任务、暂停与代理关闭均保留，结果和 before/after 摘要与 Root comparison/prepared 一致。未输出真实行、账号标识、私有数据库键后缀或配置值；快照不证明 DDL/index/trigger。

操作器摘要保持 `1c72c9…`/`06659f…`/`9f8800…`。prepare 复用 real03 已完成的冷备和保存 snapshot，不再复制冷备或打开 live DB；分别精确核对 live/backup 库存。先前获准的库存审阅确认各 78 项、两条精确 vendor link，路径/type/bytehash/target 相同，仅六处权限收紧，链接未跟随。A 首次库存分析误沿用“最多一处权限收紧”假设，后依据真实保存库存改正，未放宽操作器。Root 的 console 旧 build8 标签也在执行前改为 oldBuild9，原稿保留未执行；两者都不是产品/runtime 首失败。prepare/compare 各 3库/33表/任务2 硬断言已在执行前补齐。stage 替换失败会尝试还原旧 App；后置收据/detach 失败只报错并保留旧 App，不代表自动降级。

Root 的安装/GUI/OS 事实仅按保存收据归属 Root：同一源码和三摘要，Native/worker 各 1、给定 PID 配对及父/组关系吻合，GUI version10/暂停/代理关闭、身份需重新核对且外部动作停用、取消任务 2、记忆 1、API 仅配置元数据。该区间无 getter、连接/归档/恢复、SDK/身份/模型动作。正常 CmdQ 后 OS 查询 exit0、自有进程 0，App 退出码为 null/未知，退出后未读 App AX，也未终止用户其他 SDK。保存 mount 收据为 attach 成功、detach exit0、观察时已卸载；A 没有新 OS/挂载操作。C 的实际 DMG 审查仅引用 Root 已集成的 522180ae/f529f514…记录，A 没有重复验签或重开该产物。

A 的保存 metadata checker 曾把 actualArtifactNonAuthor 当布尔值；实际是演员标签 C，纠正后只续做未完成的 metadata 检查，未改输入或重跑快照。最初 REPL 闲置重置发生于代码执行前，同样不计产品/测试失败。公开收据绑定 12 JSON + 3 操作器，区分这些审阅准备问题与真实执行。

本结论不提升完整凭据升级、Keychain/API 密钥往返、模型/Codex 兼容、真实授权路线、首次用户、完整 lifecycle、菜单或睡眠唤醒；系统钥匙串弹窗缺席也未证明。A 未读 liveDB/profile/backup树/Auth/Keychain 或后续真实会话，未运行 App、SDK、GUI、PS、网络、操作器或已有测试。详见 `evidence/phase4/native/build10-installed-runtime-review.json`。
