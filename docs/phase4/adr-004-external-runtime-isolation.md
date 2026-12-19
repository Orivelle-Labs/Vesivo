# ADR 004 — 外部程序使用 Vesivo 独立状态

2026-11-25。**隔离实现及有界检查已集成，新签名候选与实际登录尚待验收。** 本人先否决读取或修改 `~/.codex/AGENTS.md`，随后要求 Vesivo 使用的外部程序不能使用本机其他应用的任何配置。此决定覆盖先前复用本机 Codex 登录和飞书共享凭据的设计。已安装 build2 不满足新要求，已正常退出，不再用它继续接入或实测。

## 边界与迁移

- 随包 Node、飞书 CLI 及可选外部 Codex 均使用 Vesivo 数据根下的独立 HOME、配置、凭据、缓存、临时和工作目录。启动环境采用明确名单，不继承宿主代理、TLS 文件、NODE_OPTIONS、插件、workspace、token 或 SDK 配置变量。
- 只复用已校验的程序代码和必要系统运行设施；不复用其他应用的用户或系统应用配置、登录、指令、技能、插件、历史或安装标识。操作系统运行库、DNS 和系统证书信任属于必要平台设施，不作为读取其他应用配置的通道。
- 各子进程须由操作系统约束可读写目录和服务。仅覆盖配置值或重定向 HOME 不足以证明隔离；无法启用约束时接入保持未就绪，不回退宿主状态。
- Codex 使用版本化内建 Vesivo 指令和独立 GUI 登录，不读取、复制或修改宿主 AGENTS、auth.json、config.toml、installation_id。新的安装标识由受控 SDK 在独立目录正常产生，之后继续执行原有指纹、主体、low、工具、用量和回收核对。
- 飞书不导入旧配置、App Secret、token、master key 或 DPoP key，不执行会复制宿主 master 的 `keychain-downgrade`，不关闭 DPoP。独立凭据必须由官方受控流程重新建立。
- 官方认证页面也须有明确隔离边界，不能悄悄沿用普通浏览器会话。具体 GUI 登录机制在可行性核对后固定；本轮不自动打开旧认证流程。
- 旧共享配置保留作历史记录，标记需独立连接。启动、恢复、清除均不得通过旧引用访问或退出宿主登录。账号、任务、许可、墓碑、已用及未知冻结不重置，不重放旧动作；新的接入与模型指纹需要本人重新核对。

Vesivo 自己的逻辑账号 UUID 与外部 SDK profile 分开处理。独立 profile 使用新的存储实例，既有逻辑 `configInstance` 保留；同一 app/tenant/user 完成新的独立登录并由本人确认后，旧任务和未知冻结仍可查看。迁移一次性暂停、关闭代理并撤销旧读取/动作许可，保留许可历史及用量；重新授权继续累计原政策用量和冻结。不同主体仍按原规则隔离。清配置保留本地历史时只更换 SDK profile 实例，彻底清除才按原语义重建逻辑身份。

## 已确认的实现约束

飞书官方 1.0.100 源锁为 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`。其 macOS master service 固定为 `lark-cli`，Secure Enclave tag 固定为 `keysigner`，修改 HOME 并不能隔离这些服务。官方文件凭据读取失败还可能回退系统 Keychain。因此原始官方资产不能仅凭环境变量宣称已隔离。

官方已有的文件 master 和软件 DPoP fallback 提供一个待验证路径：在 SDK 启动前由操作系统拒绝共享 Keychain/Enclave 通道，仅允许独立目录；SDK 在这些通道不可用时正常生成自己的文件 master 和软件 DPoP key。该路径不更改官方二进制、不复制秘密、不改 Bearer。仍须证明所有相关 IPC 被拒绝、fallback 正常且错误不回退宿主；当前不记为通过。

官方锁定的 go-keyring 会调用 `/usr/bin/security`；随包 worker 的精确 exec 名单仅允许已验证 Node/CLI，禁止此命令。直接 Security/Enclave 通道由继承的 Mach/IOKit 限制阻断。官方文件 master 由其正常 fallback 随机创建，权限0600、目录0700，无需 Vesivo 预置或复制。此为源码可行性结论，尚无真实独立登录验收。

官方默认 `preferred` 允许凭据发行前在本地失败时改用 Bearer，不能沿用为 Vesivo 独立接入的默认行为。新配置须经固定官方操作设为 `dpop required` 并核对自己的配置，登录后还须验证 DPoP token、可用状态和独立软件 provider。失败即停，不自动降级或反复重建。软件 DPoP 不等于 Secure Enclave 硬件保护；其私有文件由独立目录和权限保护。此固定本地 SDK probe 和实际登录属于下一个具体实测计划，本轮尚未运行。

Node 的 OpenSSL 配置也必须由 Vesivo 明确提供，不读取系统 `openssl.cnf`、宿主模块目录或继承相关变量。子进程 umask 固定，不能受宿主设置左右；不修改父进程或系统 umask。系统代码/证书运行设施的窄例外不允许 SDK 读取这些应用配置。

签名构建里的 Node V8/SQLite 与 CLI `--version` 检查也不沿用旧宿主环境。仅供构建使用的 `owned_runtime_plan` Rust example 直接引用生产 `external_runtime.rs`，生成新私有 profile、明确环境和同一 OS 策略，并追加禁止全部网络；它不启动 SDK。构建脚本在该策略内执行两个固定、20秒上限的检查，其自身进程的临时私有 umask 在同步执行后恢复。这个 helper 不进入分发包，不增加产品 IPC、依赖或随包资产。实际签名字节的检查由下一次候选构建拥有；目前只完成编译和无 SDK 的 plan 验证。

build3的两次未封存构建分别因错误选择发行 Node 作为构建驱动，以及复制的解释器文件名不符合 Tauri argv 约定而中止。原始日志和专用签名 Keychain 清理证明分别保存在 [首失败](../../evidence/phase4/build3-first-build-failure.json)、[第二次失败](../../evidence/phase4/build3-second-build-failure.json)；均未安装、登录或推理。修正仅为项目内构建工具选择：从既有来源锁一致的缓存复制原始 Node 到 `.local/phase4-build-tools/pinned-node24/bin/node`，保持随包运行权限。现在 preflight 在导入签名身份之前，用实际解释器执行固定 Tauri `build --help`，验证库加载与 argv 组合；无新依赖或产品命令。该稳定副本不位于会被资源准备重新解包或签名的目录。

平台 DNS 现只开放两个 mDNSResponder Unix socket 的固定连接操作、必要别名元数据及系统 resolver 文件，不开放额外 Mach 服务、目录写入或其他应用配置。Node/CLI 的最终 OS 例与 Codex 的独立 C 解析例分别通过，Codex 例同时确认合成宿主文件不可读、loopback 连接仍拒绝。[DNS 与旧目录清除收据](../../evidence/phase4/native/owned-dns-and-legacy-erase.json)保留直接执行来源，不代表实际 SDK 登录或 TLS 握手通过。

普通迁移和清配置保留旧 Vesivo 历史。只有本人确认的“彻底清除”在 worker 与本应用凭据清理成功后，由 Native 删除当前规范数据根下固定 `lark-config` 子树：不读 JSON、不解析秘密引用、不跟随链接、不退出宿主登录；错误不得显示全清成功。目录并非宿主飞书配置，因而不靠放宽 worker 的旧目录拒绝来处理它。

不能笼统禁止系统证书验证再关闭 TLS 来凑连接。已完成 [纯合成 OS 探针](../../evidence/phase4/external-runtime-isolation-os-probe.json)：仅信任项目生成的公开证书、空 Keychain 搜索、禁止网络，Mach 全拒时证书验证失败；只放行 `com.apple.trustd` 与 `com.apple.trustd.agent` 时正确主机名通过、错误主机名仍失败。因此仅允许这两个必要平台证书服务，其他应用配置、CFPreferences、Keychain/Enclave 通道仍禁止。该探针不证明实际 SDK、凭据 fallback 或 TLS 握手通过。[Go 锁定版本 TLS 实现](https://raw.githubusercontent.com/golang/go/go1.26.8/src/crypto/x509/root_darwin.go)确实使用系统 SecTrust 验证；不是允许 SDK 读取其他应用的配置。

Codex 唯一受支持源码仍锁定 `581161ab41e643d942e1e1b5f561034060bf18e3`。其配置加载器即使使用独立 HOME 仍尝试 `/etc/codex/config.toml` 和 macOS managed preferences；全局指令提供者也独立于项目文档开关。须在进程启动前阻断这些读取，且保证 SDK 安全处理，不通过先读后覆盖实现隔离。外部 ChatGPT/Codex 程序不复制、修改或重签。

隔离也不能把强制管理要求隐藏为缺失。Native 在任何 SDK bootstrap、inspect 与敏感使用前，只核对两份固定机器策略的元数据及两项 forced 布尔值；存在、异常或不能确认缺失时停用 Codex，清旧 proof/ready，不读取正文或偏好值。普通默认配置不进入强制判据。公开 Boolean API 没有独立服务错误通道，限制如实保留；不是实际受管机验收。详见[源审与定向证据](native/codex-machine-policy-guard.md)及[非作者审阅](user/independent-codex-machine-policy-review.md)。

GUI 公共契约已固定：`model.codex.login.start/status/open/cancel` 只接受受支持程序引用、本人独立登录同意或当前 attempt UUID，不接受 URL、路径、token、argv 或环境。完成登录仍需 inspect 和显式保存。`connection.prepare` 只接受 `acceptIndependentStorage:true`；旧共享参数拒绝。Native/worker 的独立运行能力与当前连接是否已独立登录分别证明，不能用能力 marker 代替实际登录结果。

认证使用专用、无产品 IPC 的临时 WebView，`incognito=true` 在锁定 Wry0.57.3/macOS 实现中选择新 `nonPersistent` data store，不使用已有 WebView 配置或普通浏览器 profile。禁止弹窗、下载和设备权限，只允许固定官方认证导航；Codex 回跳绑定 SDK 返回链接里的唯一 `127.0.0.1:1455` 或 `:1457` callback/success。不能支持的身份提供者或组织跳转准确停止，不转到宿主浏览器。取消、到期、完成和退出回收独立窗口。真实服务是否接受该认证方式仍待新候选验证；见 [锁定 WebView API](https://docs.rs/tauri/2.12.3/tauri/webview/struct.WebviewWindowBuilder.html)。

## 文件所有权与最少完成条件

主分支为 `feature/vesivo-isolated-external-runtimes`。主负责本 ADR、公共契约、集成、真实调用账本及下一个候选计划；A 负责 Codex 原生 profile/登录/指令/沙箱及 Rust 测试；B 负责 Node/飞书环境、连接迁移和受约定的启动隔离；C 负责现有模型与连接卡的局部 GUI、说明及对应合成测试。实际账号、安装、签名与网络实测仍由主串行协调。

依次完成：固定独立目录及能力证明契约；证明禁止读取宿主配置/凭据的 OS 约束；实现旧共享状态停用及新 GUI 连接；用合成目录覆盖污染、别名、错误、取消和重启；运行受影响类型/Rust/后端检查并交叉审查。完成后再冻结新的源码和签名产物，提出具体安装与独立登录/模型实测计划。未通过前不沿用 build2 的 SDK 就绪状态或推理额度，不用旧包成功代替新隔离实现验收。

build2 的实际安装升级证据继续保留；API 曾有一次原生生产尝试以 auth 失败，用量未报告、11200 保留为未知冻结，未重试。Codex 仅有一次检测和一次旧设计检查，没有保存或推理。该历史不证明独立接入成功，详见 [实际记录](candidate-01-real-execution.md)。
