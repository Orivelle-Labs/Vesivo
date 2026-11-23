# 原生宿主说明

`src-tauri/` 是独立的 Tauri 2 Rust package。首发产物为 Apple Silicon `.app`，最低系统声明 macOS 15。窗口采用定稿布局所需的原生 overlay 标题栏（1248×900，traffic lights x18/y23）；菜单栏提供恢复窗口、勾选暂停状态及显式退出。关闭主窗口只隐藏，Cmd-Q/菜单退出会向整个自有进程组发出 SIGTERM、有界等待并强制回收剩余子进程，避免 worker 先退出而 CLI 留存。退出不等待 stdin 写锁或已满管道。single-instance 插件先于业务 setup 初始化，第二次启动只恢复已有窗口。

原生读取 `Contents/Resources/resources/`，用**编译进程序**的 manifest 对每份随包文件逐项校验 SHA-256，并拒绝资源根或相对路径任一层的符号链接、遍历和缺失文件。CLI/Node 摘要另与编译时锁文件交叉核对。只能启动此目录内的 Node/CLI，固定 worker 入口、清洗环境，PATH 限系统目录；不依赖开发 PATH、Vite 或源码工作树。真实打包前必须先运行根目录 `npm run assets:prepare`，源目录或 manifest 变更后重新编译；不得把开发时空 manifest 用于验收。

`vesivo_call` 仅接受 `shared/ipc.ts` 对应方法，Rust 对请求和每种参数使用拒绝未知字段的类型化验证。私有 runtime.sleep/wake/shutdown、native.bump 与凭据协议均不能由 renderer 调用。第二阶段没有真实发送方法。worker 的官方授权链接 effect 仅在 connection.openBrowser 被原生消费：HTTPS，open.feishu.cn 精确 `/page/cli` 或 accounts.feishu.cn 的 `/oauth/` 路径；拒绝其他来源、凭据、非标准端口和片段，不执行 hint。

worker 的 JSONL 响应采用独立读线程及 requestId pending map，不在等待读窗口时锁住 stdin；暂停/取消可并发到达。状态事件转为 `vesivo://state`，原生合并模型非敏感配置。macOS NSWorkspace 的真实睡眠/唤醒通知通过 FIFO 送往同一 worker，休眠时原生立即阻止新活动；唤醒不会新增许可或自动调度读窗口。没有创建系统启动项、守护进程或修改电源设置。

## 本机数据和密钥

默认数据目录为 `~/Library/Application Support/Vesivo`（0700）。开发/验收只能在**宿主启动时**用绝对 `VESIVO_DATA_DIR` 指向项目隔离目录；renderer 无权设置路径，HOME 保持真实值。`native.sqlite` 为0600、版本化迁移至 user_version=2，保存 endpoint、model、密钥记录 UUID、pending attempt ID 及非正文安全收据；不保存 API key、设备码、Secret 或原始输出。普通启动只读元数据，不访问系统 Keychain。

原生 WebView 使用 nonPersistentDataStore（incognito），不依赖浏览器 cookie、localStorage 或默认 WebKit 持久数据。设置与本机状态由 SQLite/Keychain 恢复；本人 OAuth 页面仍在用户选择的外部浏览器中完成。

Vesivo 自有钥匙串 service 为 `app.vesivo.client.<数据目录SHA256前24位>`，模型账户 `api-key-<UUID>`，连接恢复账户 `feishu-pending-<attempt UUID>`。不会自动使用 Orbit/Orivelle 凭据。新密钥先记 pending UUID，再存 Keychain，最后事务切换配置；旧密钥删除失败时保留可清理记录并报明原因。不同 API origin 必须重新输入密钥。返回前端仅 `keyConfigured`/“已安全保存”，不回读已存密钥。

官方飞书注册的设备码和已创建配置结果由 worker 通过私有凭据桥交给本机 Keychain：只允许 get/set/delete、有效 UUID、32KiB 上限及固定账户前缀。异步凭据队列不阻塞 stdout 解析；原生在实际操作时重新核对当前 attempt 和共享存储告知状态，旧流程不能向新连接写入。pending 账户在写凭据前已登记，崩溃后可恢复同一结果。该协议不会进入 renderer、普通日志或诊断包。

模型 save/delete/test 和两种配置清除使用持久化 native request receipts；model 请求同时用**原始产品 requestId** 在 worker 的统一命名空间预留 revision，避免跨方法重用 ID。重复 native ID 一律拒绝再执行，不能以重试制造第二次 Keychain/模型副作用。失败可用新 requestId、当前 revision 主动核对，不能隐式重放。

model.delete 只删本应用模型密钥和配置。data.clearConfiguration/data.eraseAll 还删所有已登记的本应用连接恢复凭据；与官方 `lark-cli` 的共享 Keychain/加密目录无关，不调用 logout/revoke。删除不被 Keychain 允许时保留相关本机记录并报告未完全清理。显式彻底清除仍保留不含账号/正文/密钥的 requestId、method、status 安全墓碑，防止迟到重试删除后来保存的模型；此语义须在界面说明。

## 模型协议与验证

首期只声明 OpenAI Chat Completions：地址为 API 基址（也接受已含 `/chat/completions`），原生向固定后缀 POST；HTTPS 必需，本机回环 fixture 可用 HTTP。禁止 URL 内凭据/query/hash，不跟随任何重定向。保存不会发请求，测试要求 `confirmCost:true`，请求只含固定 `Reply OK.`、所选模型、max_tokens=1、stream=false，不含聊天内容。15秒超时、响应64KiB上限；401/403、429、网络和协议错误分别分类，不向界面返回服务端原始正文/错误。

检查类型是**离线/本地替身及自有 macOS 进程测试**：严格产品方法/字段和授权边界、固定官方浏览器策略、manifest遍历拒绝、memory vault保存/删除/防重复、SQLite关闭重开后的模型和pending注册恢复、迟到尝试拒绝，以及实际本地HTTP成功、鉴权失败和重定向拒绝。另有真实随包 Node 进程测试：仅运行隔离 fixture，受控系统 PATH，子进程忽略 TERM，worker先退出后仍在3秒内被宿主回收，并按已知 PID 核对终止，不枚举宿主进程。测试没有访问真实Keychain、真实飞书或远程模型；进程替身不构成 `.app` 启动、菜单栏、系统睡眠或图形连接的真实验收。最终用例数量以最新执行记录为准。

复现（根目录先准备资产；项目 cargo cache 由主协调者管理）：

```sh
CARGO_HOME="$PWD/.local/cargo-home" DEVELOPER_DIR=/Library/Developer/CommandLineTools cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
MACOSX_DEPLOYMENT_TARGET=15.0 CARGO_HOME="$PWD/.local/cargo-home" DEVELOPER_DIR=/Library/Developer/CommandLineTools npm run tauri -- build --bundles app
```

`src-tauri/Cargo.lock` 由主 agent 显式集成锁定；开发依赖只在项目内下载。阶段三的推理闭环/任务记忆/接管和阶段四的签名、公证、分发未实现。

当前 SDK 下 release 的构建期 proc-macro dylib 若继承 `strip=symbols`，可能在签名有效、文件存在时仍被 macOS dlopen 拒绝（mis-aligned LINKEDIT string pool），上层报 E0463 找不到 phf_macros。release.build-override 仅对这些**不随包分发**的构建期资产设置 strip=none；交付执行文件继续 strip=symbols。相同锁和环境下，受控 phf@0.13.1 release 依赖构建已验证修复，不降级依赖或改系统安全设置。
