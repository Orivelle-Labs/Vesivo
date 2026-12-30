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

桌面程序和工作进程共享业务数据。消息、任务、记忆、操作账本和非敏感模型设置默认只保存在本机。[代理存储](../../crates/vesivo-core/src/agent/storage.rs)和[表结构](../../crates/vesivo-core/src/agent/schema.sql)维护事件、步骤与操作的关系。迁移保留身份、游标、操作 UUID、用量和待核对结果。

| 平台 | 数据目录与凭据归属 |
| --- | --- |
| macOS | 正式版标识 `app.vesivo.client`，默认使用 `~/Library/Application Support/Vesivo`，开发版和工程包用[独立目录](../development/build-and-release.md#本地开发)。[飞书登录](feishu.md#账号和凭据)和 [API Key](models-and-credentials.md#凭据和配置变更)在应用目录内各自保存。目录备份含密文和解密密钥，不含钥匙串中的 ChatGPT 授权与飞书登记恢复凭据。 |
| Windows x64 工程版 | 当前用户本地应用数据目录下，调试版使用 `Vesivo-Development`，安装包使用 `Vesivo-Engineering`。两者都拒绝 `VESIVO_DATA_DIR` 覆盖。模型凭据由桌面用户保管，[飞书服务](feishu.md#windows-专用账户)有单独的账户和目录。正式目录 `Vesivo` 保留，凭据不自动迁移。 |

推理时，获准的消息、图片、[本人表情回应](agent.md#表情回应)、任务、资料或记忆会发给所选模型。发消息、添加表情和创建日程等操作还要核对[飞书权限和本机会话许可](feishu.md#资料消息和日历)。

### 统计与清理

[收信统计](../../crates/vesivo-core/src/inbox/data.rs)和消息、游标在同一事务内写入。每个账号的 `inbox_traffic` 按会话和 UTC 15 分钟时间段累计来信与提及数量，不保存正文、发送人和消息编号。概览按本机时间显示今天和近 7 天，统计额外保留一天以覆盖时区和夏令时变化。旧库只在首次建表时补算。

[本机清理](../../crates/vesivo-core/src/inbox/retention.rs)在升级校验通过后运行。每次清理先根据[待处理引用](../../crates/vesivo-core/src/agent/retention.rs)逐账号核对受保护消息，再移除超过 7 天的聊天、相关临时副本和过期同步记录。先提交消息库，再提交客户端索引，防止中断后重复处理保留的消息。SQLite 优先复用空闲页，空闲空间达到 8 MiB 且占文件至少四分之一时才尝试压缩。

删除正文时仍要能识别已处理的消息，并核对结果未知的写入。不同清除操作的影响见[数据、卸载与清除](../phase4/user/guide.md#数据卸载与清除)。遇到迁移或存储错误时应保留现场，按[升级失败与恢复](../phase4/user/guide.md#升级失败与恢复)处理。

## 从启动到退出

原生壳只启动固定路径的 Rust 工作进程。macOS v5 应用包含宿主、工作进程和飞书 CLI 三个可执行文件，界面使用系统 WebView。工作进程启动随包 CLI，Windows 工程版由飞书专用服务启动官方 Windows CLI。资源缺失或被替换时停止使用该包，不回退到系统 PATH。

[macOS 资源校验](../../tools/phase4/integrity.mjs)和 [Windows 资源准备](../../tools/windows/prepare-assets.ps1)按平台核对随包文件。1.1.0 封存的 Node、旧业务 JS 和旧启动文件只用于[旧版验包与回退](../testing/rust-transition.md)，不再随 v5 分发。

macOS 的[数据接管](../../src-tauri/src/takeover.rs)先检查原库、副本和已有事务。原生壳收到首份本地快照、确认应用交换并登记成功后，才发送一次启动信号。只有此前已确认、配置完整且身份与登录保护策略核验合格的登录才静默恢复。

[启动动画](../../client/composables/useLaunch.ts)覆盖真实主窗口，在概览页完成图标落位并恢复交互。按键、点击、窗口失焦或调整大小可提前结束。系统要求减少动态效果、窗口隐藏、直接进入其他页面或启动失败时跳过动画。Windows 沿用原生标题栏。

关闭主窗口后默认驻留 macOS 菜单栏或 Windows 系统托盘，也可在「设置 → 通用」改为退出。快捷面板就绪后，左键和右键单击图标都可打开或收起同一面板。面板未就绪时，右键仍可打开原生菜单。Windows 上双击左键恢复主窗口，托盘不可用时保留可从任务栏恢复的窗口。

[电源事件](../../src-tauri/src/power.rs)由桌面宿主接收。休眠时立即取消模型请求，并让工作进程暂停活动。自动唤醒和交互唤醒连续到达时只恢复一次。唤醒不会解除用户设置的暂停。

暂停自动收集时，同一事务内关闭自主代理并使已批准但尚未派发的操作失效。恢复收信后需手动启用代理。单独关闭代理仍可继续收信。全局暂停、会话暂停和人工接管各有作用范围，见[接管与暂停](../phase4/user/guide.md#接管与暂停)。

完全退出时停止调度、取消模型请求并回收应用自己的工作进程和 CLI 子进程。恢复时重查当前身份、读写许可、有效期及接管状态。已经发出的远端请求可能晚于退出完成，应沿用原操作记录核对。旧版实机观察见 [1.0.0 build27](../phase4/release-candidate.md)。
