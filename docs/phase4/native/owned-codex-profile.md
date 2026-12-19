# Vesivo 独立 Codex profile

本轮按用户最新要求取消共享本机 Codex 登录、配置和全局指令。此实现没有启动真实 Codex、登录账号、读取个人配置/指令/token、访问真实 Keychain、修改全局环境或调用模型服务。旧 build 2 候选与其历史验收不证明此变更已经签名或完成真实登录。

## 固定来源和目录

唯一外部程序仍是已审阅 ChatGPT.app 内兼容的 Codex 二进制，版本 `0.171.0-alpha.13`，源码 `581161ab41e643d942e1e1b5f561034060bf18e3`。detect 只检查该二进制文件的元数据。其代码不复制、不修改、不重签。

profile 位于规范 Vesivo 数据目录的 `external/v1/codex`。本子进程 `env_clear` 后固定 HOME、CFFIXED_USER_HOME、CODEX_HOME、XDG config/cache/data/state/runtime、TMPDIR、cwd。没有读取或继承宿主 HOME/CODEX_HOME 的配置；独立目录不从旧 profile 迁移内容。Native 只读 owned 配置和安装标识，auth 只核文件元数据。配置读取有长度上限、单链接/owner 检查与 O_NOFOLLOW；符号链接、非普通文件及超大 auth 拒绝。

独立规则为 `src-tauri/instructions/vesivo-codex-v1.md`，使用 include_str 编入 Native，由原生签名字节绑定，不增加 27 项运行资源。规则只整合既有 Vesivo 单决定/动态工具协议。公开来源固定 singleton `{path:'builtin:vesivo-codex-instructions:v1',sha256:<compiled text SHA-256>}`。保存、核对、指纹及运行均要求此来源和 `profile='vesivo-owned-v1'`。

旧 saved Codex 缺 profile 标记仍能反序列化，公开显示 `reconnect-required/needs_check`、ready=false、空 instructionSources。不打开其旧路径，不自动恢复登录、核对或就绪。账本、unknown 冻结与预算不重置。

## 锁定 SDK 的依据

- [CLI 正常 app-server 入口](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/cli/src/main.rs) 使用 LoaderOverrides::default；HOME 隔离不能自动跳过系统配置或 macOS preferences。
- [File auth](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/login/src/auth/storage.rs) 的 File 分支只用给定 codex_home 的 auth.json；Auto/Keyring 是不同分支。Vesivo 最高 session override 强制 file，并核对有效配置。SDK 原子写 auth.json 自身使用 0600。
- [installation_id 正常机制](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/runtime-agent-instance/src/installation_id.rs) 在 codex_home 下共享锁读取，必要时独占锁生成 UUID、flush、sync_all。首次独立 bootstrap 只允许 SDK 正常创建缺失 ID；完全回收后由既有 InstallationGuard 锁定并核对。Native 不造 UUID 文件、不复制宿主 ID、不自动修复已有无效 ID。子进程 umask 固定 022，保留 SDK 的 ID 0644；父目录 0700，auth 仍由 SDK 自身 0600 写入。
- [登录处理](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/app-server/src/request_processors/account_processor.rs) 使用公开 account/login/start、completed、cancel，app-server 明确 open_browser=false，浏览器流程期限 10 分钟。
- [回调服务器](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/login/src/server.rs) 初始 auth.openai.com/oauth/authorize，回调 127.0.0.1:1455 或 1457 的 /auth/callback。[success_page](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/login/src/success_page.rs) 同端口 /success，query 可能含 id_token，不能进入 IPC、日志、标题或错误。SDK 在 1455 冲突时会尝试 GET /cancel；本子进程禁止向 loopback 外连，不能取消其他实例。

## OS 与模型保护

seatbelt 从 deny default 开始，只允许精确 SDK 代码、受控 owned 路径及必要平台运行库/DNS/公开 TLS 根。Mach 只允许 com.apple.trustd 与 com.apple.trustd.agent；不放行 securityd、CFPreferences、其他 Mach 服务或 IOKit。系统 /etc/codex 与 /private/etc/codex 的读取/存在查询返回 ENOENT；这是 OS 拒绝，不声称 SDK 不尝试查找。

dyld 的必要例外依据本机 Apple `dyld-support.sb`：literal `/` 供 libignition openat 根；两个固定 OS Cryptex 运行库位置与其祖先元数据。批准的 executable/owned 路径祖先只允许元数据，不允许枚举或读取其他用户文件。没有导入整个 system.sb。

全局/项目指令、skills、plugins、历史和持久线程仍不进入模型；项目发现限制在全新 scratch/cwd。独立 OpenSSL 空配置指向本次 scratch，不读系统 OpenSSL 配置。Native 创建 instructions、catalog、空配置为 0600，目录 0700。

原安装标识锁、有效配置/受管要求核对、主体及路由指纹、固定 low、单动态工具决定、usage、取消/回收与不可逆 quarantine 保留。新登录先使旧 Codex proofs/ready 失效并确认旧 SDK 回收；API 活动配置不切换。Native 两处 API HTTP client 关闭隐式系统/环境 proxy，仅使用 GUI endpoint。

## GUI 契约与清理

`model.codex.login.start/status/open/cancel` 成功都返回严格五字段 attemptId/status/expiresAtMs/canOpen/reason。SDK URL 只在 Native 内保存，官方 URL 交由 root 的独立非持久 WebView helper 打开。迟到 attempt 不得打开或关闭新窗口；terminal 状态 canOpen=false。complete 必须在官方 completed 成功、account/read 主体与有效配置核对、完整回收后发布；它不保存模型、不生成 proof、不使模型 ready。仍需 inspect 后本人显式 save。

主窗口 label 和本地可信 origin 双重保护产品 IPC；认证窗无产品 IPC。所有 snapshot event 只发 main。完成/取消/到期、清除及退出关闭对应独立认证窗，不打开宿主浏览器。

model.delete 删除模型配置/API key/临时上下文，保留 owned 登录。data.clearConfiguration/eraseAll 在停止与回收确认后删除 owned Codex profile 含本地 auth，失败不能宣称成功；不调用宿主或服务端 logout/revoke。

## 检查与剩余边界

准确 command、筛选、失败保留和 SHA-256 见同名 evidence。首次短名配 --exact 得到 0 tests，仅作编译检查。旧 Codex 矩阵首轮为 54 passed / 2 failed / 1 ignored；取消 deadline 诊断与合成目录权限修复后只重验受影响集合，没有累计成新全套通过。OS 合成探针仅是一项聚合行为例，前八次失败/准备偏差及最终通过分别保留，不能算九项通过。

协议替身验证正常 UUID 创建时序、独立环境、官方登录/取消/迟到结果、rules pin、旧保存项失效及资源回收；它不是实际锁定 SDK 的行为验收。真实 SDK bootstrap、独立账号登录、组织策略/受管偏好在此隔离下的兼容性、非持久 WebView 登录和新签名候选均未运行。不放宽任何保护来将这些缺口写成通过。

A 固定实现截点另保留一项已移交主的生命周期问题：既有 graceful_quit 在 cancel 后只等待 50ms，新增长时登录需要确认 SDK kill/reap 后再退出，并对无法确认的退出给出失败反馈。未将该问题写成已关闭。
