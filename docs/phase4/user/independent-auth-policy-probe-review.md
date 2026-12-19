# 认证导航策略与公开 OS 探针：独立源码审阅

C 非作者只读审查主固定 `73d794f62d34973f18c7ceb9acfacb030a8f982d` 的 `src-tauri/src/lifecycle.rs`，及 `431978c4d287db08c9625762887dccd228c1ded0` 的四个公开输入（C fixture、Node runner、OS 探针收据和 ADR 增量）。从 Git 固定对象读取，不读主活动树、私有 harness、SDK 配置、登录材料或真实 profile；不运行探针、语法检查、Rust/Node 测试、App 或 SDK。此独立审阅仅覆盖所列主作者文件，不是 C 自己 GUI 的独立审查。

认证入口保留官方来源约束：飞书初始链接限既定 HTTPS 主机/路径；Codex 初始链接限 `auth.openai.com/oauth/authorize`，唯一 redirect_uri 限 `127.0.0.1:1455` 或 `:1457` 的 `/auth/callback`，无凭据、fragment 或回跳 query。后续 Codex 回跳与该次链接端口一致，仅 callback/success；其他导航限各自官方 HTTPS 主机，拒绝跨用途、任意 loopback、非官方来源和 URL 凭据。阻止不支持跳转时只写固定标题，没有日志或事件输出完整 URL/query；其中可能含令牌的 query 不下发 UI。此为导航策略，不是所有子资源网络访问的白名单证明。

新窗口明确请求 incognito，禁扩展、开发工具、链接预览、新窗口、下载与权限请求；构建失败给固定错误，没有系统浏览器 fallback。C 核对了这些构建参数，未独立运行或重新取证 Wry 的实际 macOS data-store 实现。关闭函数会尝试清理两个用途，即使一个失败也不跳过另一个。

调用前提仍需主/A 独立接线保证：该 helper 只接收当前 Native 自有 attempt 的 URL；远端认证窗口不能访问产品 IPC；已有窗口按用途 label 复用，因此新 attempt 前及取消、到期、完成、退出时须回收旧窗口，不能将旧窗口/旧 callback port 当作新 attempt。这里只审生命周期 helper，不替代 lib.rs 的 main-only IPC、emit_to、调用时序或实际窗口回收验收。第三方身份提供者/组织跳转不在名单时停止，真实认证兼容尚未证明。

公开 C 文件实际 SHA-256 为 `55f1e535cb598dd94cac040a19dedfed248de43e19351559d78007fd635faab8`，与固定 OS 收据一致。它只读取调用者提供的有界证书文件，设置该证书为唯一 anchor、空 Keychain 搜索、禁网络 fetch，分别验证正确与错误主机名；没有 SDK、SecItem 凭据或 socket 调用。公开 runner 将 fixture/env/cache/输出限制在项目内的专用运行目录，固定系统工具参数，保留首运行结果；检查阶段核对源、binary 和证书摘要，比较 Mach 全拒与仅两个 trustd 名称的结果。

公开收据明确：首次实际 OS 结果来自项目私有 harness；C 文件逐字一致，公共 runner 后提取且未重新执行。C 只独立核对公开源摘要，未读取私有 binary/证书/raw receipt，所以不将它们的公开摘要说成 C 重新核验过实物。所记正确主机名在 TLS-only 策略通过、错误主机名仍拒绝，支持该合成 SecTrust 范围内的观察；不证明实际 SDK、TLS 握手、文件凭据 fallback、完整宿主配置隔离或精确 Native 子进程策略。不能由这项结果推断所有 trustd 请求都没有其他行为。

本范围 **0 个确定实质问题、0 个未关闭源码阻塞**；以上调用前提和未测范围保留，不提升真实验收项或宣称新候选完成。独立摘要与来源边界记录于 `evidence/phase4/ui/independent-auth-policy-probe-review.json`。
