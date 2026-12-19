# build23 无活动生命周期补齐

2026-11-28。工程基线为 `83e4cf979946cd88d609a462cbfa424043f0ec7b`，分支 `feature/vesivo-independent-lifecycle`。本文件与 [Root 本轮计划](../keychain-independent-acceptance-plan.md) 对应，仅准备运行方案。实际启动、GUI、进程观察和最终结论由 Root 串行记录；A 没有执行这些动作，也不以本说明独立验收自己参与实现的 Native。

## 已有证据与本次最少范围

当前签名 build23 的受控启动、资源运行、实际 Cmd-Q 和自有进程归零已有 [owning 记录](../../../evidence/phase4/native/build23-local-resources.json)。旧 build13／14 已有单实例、关窗常驻和重复二进制恢复；[build13 窗口记录](../../../evidence/phase4/build13-window-lifecycle.json)明确实际托盘恢复未做。旧记录继续保留，不把它们改写为当前版本的托盘通过。

本组仅一次主启动和一次重复调用，最长20分钟；从既有 `/Applications/Vesivo.app` 运行 build23，不构建、重签、安装或修改系统。Native 摘要必须为 `66dca3f203f97bc1c3a50886255cfa7d392b8a5b6c5c27e09db34878035c6d29`，签封来源为 `05b75c729ecb4d08ebafef2fa5536b05d5e9f99b`。启动和退出是这组新增窗口／托盘检查的必要外壳，不另加独立重复试验。

A 工作树下已创建 `.local/independent-lifecycle/build23-empty-01/{data,tmp,receipts}`，目录均700，`data` 准备时为空。没有复制任何原用户数据、账号、凭据或 Codex 配置，也没有打开数据库。旧 API profile、默认 Application Support 和原账本均不读取或修改。

## 空 profile 的源码边界

|入口|本轮相关行为|
|---|---|
|`lib.rs:data_directory/setup_services`|显式绝对 `VESIVO_DATA_DIR` 优先；在该目录打开 Native SQLite、启动随包 worker，注入模型元数据和读取 snapshot。|
|`model.rs:SystemVault::for_directory/open_with_vault/metadata`|构造 service 名不调用 Security；新库没有模型或凭据引用，默认 API 元数据为 null，不读取密钥。|
|`codex.rs:CodexRuntime::new/clear_contexts`、`codex_policy.rs:Guard::native`|只构造 Guard，清理本目录上下文并建立空 owned 根；这里不执行机器策略检查、Codex 程序或生成登录／配置文件。空 Codex 目录本身不等于已配置 Codex。|
|`service.mjs:constructor`、`worker.mjs`|默认 disconnected/unverified、暂停；初始化没有身份核对、刷新、发现或轮询。CLI／连接对象构造只保存参数。|
|`AgentRuntime` 构造与 `#cycle`|默认关闭，无启动 kick。托盘恢复全局活动会 kick，但关闭、未核对身份、模型未配置及无任务／策略使调度第一层返回。|
|`lifecycle.rs:setup_tray/show_window`|“打开 Vesivo”只显示既有主窗口；“暂停代理活动”调用本地 `runtime.pause`，不建立连接或模型配置。|
|`lib.rs:run/graceful_quit`|单实例插件先于服务 setup；关闭主窗口改为隐藏。Cmd-Q 沿正常退出路径停止 worker／既有作业后退出。|

前端初始化仅订阅本机事件并刷新 snapshot。空 profile 的工具栏“继续活动”会被未就绪身份禁用，因此本组用已有托盘暂停项核对状态，不改按钮或授权条件。正常 Native HOME 保持系统用户上下文，不使用曾导致公开诊断探针差异的私有 `CFFIXED_USER_HOME`。

以上是应用控制路径的说明，不是对 Apple/WebKit 框架所有内部 I/O 的观测。遇到意外系统授权提示、账号、活动或数据绑定异常，Root 保留失败并收尾，不处理新的钥匙串授权，不把源码无显式调用等同于系统层零调用证明。

## 固定操作器与执行顺序

单模块位于 A 的 `.local/independent-lifecycle/lifecycle-ops.mjs`。Root 使用已有固定 Node24 执行；模块不操作 GUI、不发送 IPC/RPC、不查钥匙串、不发送信号。实际模式要求显式 `--root-only`。所有产物在本组目录内以 `wx`／600 保存，主、副进程 stdout/stderr 私有保留，不输出正文。

1. Root 刚刚确认已运行 Finder 的 CUA GUI 可用后，写 `receipts/gui-ready.json`：`at` 为该次观察时间，`observedBy: "Root"`、`source: "CUA existing Finder"`、`guiAvailable: true`、`noNewApplicationLaunched: true`。启动要求观察不超过60秒。既有 IOConsoleUsers 查询没有锁字段，仍为 unknown；不重复探针，也不把 GUI 可用等同底层锁状态证明。
2. `launch --root-only`：先核 Native 摘要／Info build23、无已有 Vesivo／随包残留、数据为空，预留一次启动并记录20分钟原始期限，再以显式 DATA 和正常 HOME 直接启动固定二进制。环境不继承代理、Codex、Node 调试或额外宿主配置变量。Root 确认实际 build23 主窗口及无账号状态，再运行 `checkpoint initial --root-only`。该检查要求同一 Native 和唯一 worker、各自数据库路径绑定。
3. `second --root-only`：同一二进制使用另一个尚不存在的 sentinel DATA；须第二进程退出0、sentinel 未创建、主 Native／worker PID及 worker group 不变。这个调用不声称托盘动作。
4. Root 实际 Cmd-W，观察主窗口隐藏且进程仍在，再 `checkpoint window-hidden --root-only`。仅 SQL／进程存在不能证明窗口隐藏。
5. Root 通过实际菜单栏图标或“打开 Vesivo”菜单恢复窗口，再 `checkpoint tray-restored --root-only`。保存实际 CUA AX／截图来源和所用入口；无法定位时保留工具限制，不反复猜坐标或用 osascript。必要时留给本人一次动作，不用第二启动冒充托盘。
6. Root 在托盘取消勾选“暂停代理活动”，检查勾选、tooltip、UI和存储的 paused=false；运行 `checkpoint resumed --root-only`。代理仍关闭，业务表必须空。随后重新勾选，运行 `checkpoint paused --root-only`，要求显式存储 paused=true。Tooltip分别为“Vesivo · 代理活动就绪”和“Vesivo · 代理活动已暂停”；前者不表示代理已启用。
7. Root 实际 Cmd-Q，运行 `observe-quit --root-only`，只观察已知 Native／worker和固定随包进程收敛。主 App 退出码未知，观察器不发送信号。退出后不再通过 getApp 获取该 App，避免重新启动默认 profile。

如果初始 checkpoint 或数据库快照失败，退出观察仍可用：回退到已知启动 PID、固定随包路径和启动前无残留条件，记录 fallback，不能据此称生命周期通过。若 Cmd-Q 输入未派发或退出未确认，保留该子项；正常设置按钮退出可用于收尾，但须据实标明入口。

## 证据与完成条件

`receipts/` 保存 `launch-reserved`、`normal-launch`、`initial`、`second-instance`、各 checkpoint、`normal-quit` 及首个失败。Root 的 GUI 观察单独保存；helper 永不自动标记整体生命周期通过。

只读 snapshot 核账号、授权、策略、任务、调用、上下文、记忆、外部操作，以及模型／凭据／Codex配置均0，身份未核对、OAuth未连接、代理关闭；仅许可 `runtime.pause` 请求。初始化产生的本地 generation 和默认 API 协议不是账号或凭据。实际暂停切换必须有落盘值，不能用缺值默认暂停替代。

完成本组后，Root 将实际 GUI 与进程／SQL来源合并并交非作者核对。真实物理 sleep/wake 未执行；不开新 App 验证这一项，不模拟系统通知，不改时钟或电源设置。旧模型、飞书、身份额度和全部已用／未知冻结仍保留。

准备阶段只进行了操作器语法检查及一个纯聚合 guard 目标。Root 源审要求的私有输出保留、缺初始快照仍可退出观察及只读命令超时已修正；首 cut 与日志保留。同一个 guard 重验不累计为新目标。没有执行实际 phase、进程查询、数据库打开、App、SDK、Keychain 或网络动作。
