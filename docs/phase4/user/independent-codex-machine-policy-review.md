# Codex 强制机器策略守卫：独立源码审阅

C 非作者只读审查 A 固定提交 `889087b001a4f4f187686e3e39d9f20da48adcb9` 的三个源码文件：`src-tauri/src/codex.rs`、`codex_owned.rs`、`codex_policy.rs`。只从 Git 固定对象读取新增实现、受影响入口及内嵌测试；不查询本机机器策略、CFPreferences、SDK 配置或真实 profile，不启动 App/SDK，不重跑测试。独立核对后续 `215480daa668dcd10d64dc0ce8a192177ebfbc76` 中这三份源码字节与 889 完全相同；不将该比较扩大为对后续文档/原始日志的独立复验。

守卫只访问常量机器目录与两个 mandatory 文件的元数据、固定 `/etc` 链接目标，以及 `com.openai.codex` 域两个精确键的 forced 布尔信息。Probe 接口不提供打开配置或返回偏好值的能力。目录别名、文件任意类型存在（含损坏链接）、可观测元数据错误和 forced=true 都返回同一固定 unsupported 提示，不向 GUI 输出路径、偏好值或原始错误。正常缺失仅由 NotFound 表示；文件根缺失后仍继续核对两项 forced metadata。

`CodexRuntime::new` 默认选 Native；替身只能通过 cfg(test) 下的显式注入启用，没有将整个测试构建默认改为“无管理策略”。`prepare_home` 在创建独立目录前检查，覆盖共享的首次 bootstrap/preflight 门槛；inspect 在未初始化早返前检查。verify/run 经 checked_preflight 先检查，保存时 take_proof 也重新 preflight。检查失败会 invalidate，取消已有 job 标志并清空全部 proof/ready；不会因旧 proof、旧 ready 或子进程看不到宿主配置而继续接入。该审阅不替代未修改登录模块、原生 IPC、实际进程回收或固定 SDK 上游配置语义的既有审查。

`/private` 与 `/private/etc` 必须是目录；`/etc` 可为目录，或目标精确为 `private/etc`、`/private/etc` 的固定系统链接。两种通常采用的目标写法均被接纳，未见明显的正常 macOS 固定别名兼容阻塞。C 没有为此查询本机链接或机器策略，也不将源码判断称作当前 Mac 上实测。

保留平台 API 边界：`CFPreferencesAppValueIsForced` 只返回 Boolean，没有单独的系统传输错误通道；Native 只可拒绝它实际可观测的错误。fixture 注入 Err 验证的是守卫传播错误，不能证明该系统 API 能区分后台不可达与 unforced。源码对此已有明确注释，本审不声称覆盖未暴露的错误，也没有读取值来补齐它。策略检查是各入口的时点核对，不是对管理员之后变更的持续监控证明。

范围内 **0 个确定实质问题、0 个未关闭源码阻塞**。A 报告的 7 个新增目标与 1 个受影响旧 preflight 目标首轮通过保留其作者来源，C 未重新执行，不累加成新的测试/真实验收项。三源 Git blob/SHA-256、只读范围与限制见 `evidence/phase4/ui/independent-codex-machine-policy-review.json`。
