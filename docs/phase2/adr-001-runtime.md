# ADR 001 — 随包 Node 24 专用 worker

状态：采用。基线 develop `1b4ac84`，2026-11-23。

Tauri 2/Rust 为唯一原生宿主，Vue 3/TypeScript 为本机 WebView。随 `.app` 分发官方 Node **24.18.0 darwin-arm64** 与已锁定飞书 CLI **1.0.100**。worker 直接导入一期 `src/contracts.js`、adapter、StateStore 和 MessagePoller；不引入 Rust 消息存储等价迁移，不接入 SendService。Node 用内置 SQLite，不需要用户 Node/npm、Vite 或源码目录。

Rust 校验随包清单、固定版本及二进制 SHA-256，使用绝对路径、清洗环境、固定入口启动唯一 worker。资源目录只含审核过的 JS、两份锁、必要 license 和二进制；构建时生成摘要清单，清单编译进原生程序。损坏即拒绝运行，不回退 PATH。Node 官方归档从官方 HTTPS 取得并校验已锁定归档摘要；飞书复用已核对发行资产。下载与 npm/cargo 缓存仅写项目 `.local/`，构建使用已有 CommandLineTools 的进程级 DEVELOPER_DIR，不接受 Xcode 协议或改全局设置。

worker 使用版本化 `client.sqlite` 保存连接尝试、完整绑定、发现列表、选择、动作许可、额度、运行账本；每完整账号键一个一期 state 数据库。原生独立 `native.sqlite` 保存模型非敏感配置，密钥只存专用 Keychain service。前端仅获 keyConfigured/脱敏标识。禁止首次导入一期 `.local/`。两个 SQLite 的职责不同，不存在重复消息实现。

IPC 是 JSONL 请求/响应及 `vesivo://state` 状态事件。公开类型为 `shared/ipc.ts`；原生只接受产品方法白名单，worker 再校验字段、revision、requestId 与当前完整绑定。原生消费内部官方授权 URL effect，前端不能传入浏览器 URL、CLI argv、文件路径或 HTTP API route。模型、聊天文本无授权写入入口。调用参数内的模型 endpoint 仅供固定 OpenAI Chat Completions 请求，禁重定向，不作为 shell/浏览器能力。

连接创建/登录均由用户图形操作发起。取消、重启及迟到结果用持久 session/attempt/revision 防止覆盖新决定；不 logout/revoke，不自动重复创建。读取只在用户签发的新有限许可下手动启动单窗口；每次消息分页调用及本应用重试先从持久事务预留，失败/取消不退窗口或请求额度，失败不推进一期游标。请求额度的单位是 `listMessages` 尝试，不包含每窗绑定身份核验或官方 CLI 内部凭据/网络交互，不声称全部 HTTP 流量上限。睡眠/暂停/撤销取消在途并阻止新窗口，恢复不新增许可。第二阶段原生/worker 两层没有真实消息写入方法。

生产默认数据位置为 macOS Application Support/Vesivo；开发和验收通过宿主启动时的 VESIVO_DATA_DIR 指向项目隔离目录，renderer 无权设路径。不会重定义 HOME；官方 CLI 的 Keychain/共享加密凭据仍可能共享，GUI 明示。实际触碰共享凭据需本轮明确许可。

阶段三才启用自主代理、上下文模型推理、任务/记忆及接管；阶段四才做签名、公证和普通用户分发。本 ADR 不把组织审批/新租户首次开通或真实模型请求标记已验收。
