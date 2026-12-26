# 青雀的运行架构

青雀在本机运行。正式版面向 macOS，Windows x64 仍在[工程验收](../testing/windows.md)中。界面负责展示和确认，原生壳持有系统能力，本地工作进程保存工作进度。飞书和模型请求会离开本机，退出应用后没有云端调度器接替工作。

## 一条来信经过哪些组件

| 组件 | 职责和入口 |
| --- | --- |
| Vue 客户端 | [页面](../../client/pages/)展示会话、草稿、任务和记忆。[客户端状态](../../client/stores/client.ts)提交用户选择，按当前账号和连接更新界面。 |
| Tauri 原生壳 | [Rust 入口](../../src-tauri/src/lib.rs)管理窗口、菜单栏、资源校验、进程和受限 IPC。原生层读取模型凭据并向所选服务发起请求。 |
| Rust 工作进程 | [业务核心](../../crates/vesivo-core/src/service.rs)通过[飞书适配器](../../crates/vesivo-worker/src/adapter.rs)核对身份。[收信调度](../../crates/vesivo-core/src/inbox/monitor.rs)选择可读取的会话，按授权窗口收取消息并去重。 |
| 代理与平台工具 | [运行时](../../crates/vesivo-core/src/agent/scheduler.rs)从已入库的事件建立任务，借助[原生模型桥接](../../src-tauri/src/worker.rs)生成计划。[平台工具](../../crates/vesivo-core/src/feishu/tools.rs)核对动作参数和许可，记录操作与核验结果。 |

工作进程的回复草稿回到客户端供本人审阅，只有符合[自动发送规则](agent.md#起草与发送)的来信可以跳过逐条确认。界面和模型都没有任意 shell、程序路径或通用网络代理入口。身份、会话或模型配置发生变化时，迟到结果不能覆盖新状态。

## 数据和凭据

Windows 在当前用户的本地应用数据目录下按构建类型选用 `Vesivo-Development`、`Vesivo-Engineering` 或 `Vesivo`。开发版本号 `0.0.x` 使用第一个目录。桌面程序和工作进程共享业务数据，模型授权保留在桌面用户侧。[飞书专用服务](feishu.md#windows-专用账户)另有系统账户和目录。

macOS 正式版默认数据目录为 `~/Library/Application Support/Vesivo`。macOS 应用标识为 `app.vesivo.client`。开发版和工程样包使用[各自的数据目录](../development/build-and-release.md#本地开发)。

- 消息、任务、记忆、操作账本和非敏感模型设置在本机保存。[代理数据库](../../crates/vesivo-core/src/agent/storage.rs)和[表结构](../../crates/vesivo-core/src/agent/schema.sql)维护事件、步骤与操作的关系。迁移时保留身份、游标、操作 UUID、用量和待核对结果。
- macOS 飞书连接使用应用专属目录中的密钥和加密凭据文件，见[飞书接入](feishu.md#账号和凭据)。[原生模型存储](models-and-credentials.md#凭据和配置变更)在应用数据目录内加密保存 API Key。完整目录备份含密文和解密密钥，需妥善保管。ChatGPT 授权凭据仍在系统钥匙串中，目录备份不含这些凭据。
- 业务数据默认不做云同步。模型请求可能携带获准的来信、任务、资料片段和记忆。发送消息或创建日历事件还需要相应的飞书和会话权限。

[收信统计](../../crates/vesivo-core/src/inbox/data.rs)和消息、游标在同一事务内写入。每个账号的 `inbox_traffic` 按会话和 UTC 15 分钟时间段累计来信与提及数量，不保存正文、发送人和消息编号。概览按本机时间显示今天和近 7 天，统计额外保留一天以覆盖时区和夏令时变化。旧库只在首次建表时补算。

[本机清理](../../crates/vesivo-core/src/inbox/retention.rs)在升级校验通过后运行。每次清理先根据[待处理引用](../../crates/vesivo-core/src/agent/retention.rs)逐账号核对受保护消息，再移除超过 7 天的聊天、相关临时副本和过期同步记录。先提交消息库，再提交客户端索引，防止中断后重复处理保留的消息。SQLite 优先复用空闲页，空闲空间达到 8 MiB 且占文件至少四分之一时才尝试压缩。

删除正文时仍要能识别已处理的消息，并核对结果未知的写入。不同清除操作的影响见[数据、卸载与清除](../phase4/user/guide.md#数据卸载与清除)。遇到迁移或存储错误时应保留现场，按[升级失败与恢复](../phase4/user/guide.md#升级失败与恢复)处理。

## 从启动到退出

原生壳只启动固定路径的 Rust 工作进程。macOS 由工作进程启动随包飞书 CLI，Windows 由专用服务启动同一版本的官方 Windows CLI。1.2.0 的 v5 应用仅有三个可执行文件，分别是宿主、Rust 工作进程和飞书 CLI。Vue 在系统 WebView 中运行。1.1.0 曾为旧安装器封存的 Node、旧业务 JS 和旧启动文件均已移出应用。只有安装器在核验旧应用及回退时读取旧资源格式。[资源完整性检查](../../tools/phase4/integrity.mjs)覆盖随包文件。资源缺失或被替换时停止使用该包，禁止回退到宿主 PATH。

macOS 的[数据接管](../../src-tauri/src/takeover.rs)先检查原库、副本和已有事务。原生壳收到首份本地快照、确认应用交换并登记成功后，才发送一次启动信号。只有此前已确认、配置完整且身份与登录保护策略核验合格的登录才静默恢复。

关闭主窗口后应用默认驻留菜单栏，也可在「设置 → 通用」改为退出。暂停自动收集时，同一事务内关闭自主代理并使已批准但尚未派发的操作失效。恢复收信后需手动启用代理。单独关闭代理仍可继续收信。全局暂停、会话暂停和人工接管各有作用范围，见[接管与暂停](../phase4/user/guide.md#接管与暂停)。

完全退出时停止调度、取消模型请求并回收应用自己的工作进程和 CLI 子进程。恢复时重查当前身份、读写许可、有效期及接管状态。已经发出的远端请求可能晚于退出完成，应沿用原操作记录核对。旧包在实机上的生命周期观察见 [build27 历史记录](../phase4/release-candidate.md)。
