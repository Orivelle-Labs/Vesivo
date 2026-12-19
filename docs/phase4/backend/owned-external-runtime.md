# 独立 Node / 飞书运行目录与迁移

本记录属于用户要求“外部程序不得使用本机其他应用配置”后的新实现，基线为 `ec7e265`。旧 candidate-01 的安装、模型或生命周期证据不证明本次变更已验收。本轮没有启动真实飞书 CLI、Codex、应用或模型，也没有操作 Keychain、读取宿主凭据或复制 token。对应源码和首失败摘要见 [作者收据](../../../evidence/phase4/backend/owned-external-runtime.json)。

最终 `eeb4d58` 的一项继承策略 OS 检查已通过：平台 DNS 示例成功、原隔离断言保持，二进制与 adapter 摘要前后不变。真实 SDK、独立连接及模型仍未运行；旧 owned 目录的 Native erase-only 收尾已由主协调 `5426daa` 实现并获下述独立源审。

## 运行边界

Native 在 Node 启动前准备规范数据目录下的 `external/v1/node` 与 `external/v1/feishu`，只改这两个子进程的环境和 `umask(077)`。HOME、cwd、TMP、XDG、CLI 配置/日志均为独立路径；环境从空集合建立，不继承凭据、代理、workspace、NODE_OPTIONS 或 TLS 配置。Node 的 OpenSSL 配置是 Native 新建的固定空文件，0600、单链接、0700 父目录；已有异字节或别名文件拒绝，不读取或覆盖未知配置。CLI 不继承 Node 的 OpenSSL 变量。

Node 及其 CLI 子进程继承同一 Seatbelt。只能执行随包 Node 与原始锁定 CLI；不能执行 `/usr/bin/security`。读取限应用数据、随包代码和必要平台库、公开 TLS / DNS 资产；旧 `lark-config` 和 Codex owned profile 明确禁止读写。其余 Mach 和全部 IOKit 拒绝。仅两条 trustd 服务已有主协调纯合成证书探针依据；后来加入的 dnssd 服务候选未改善实际 DNS，不能称为必要或成功证据，该未证候选已撤回。当前仍只保留两条 trustd；DNS socket 仅加入两个 exact literal 的 metadata/test-existence、write-data 和 outbound，不授予 file-write* 或父目录写权限，再仅加入 `/var`、`/etc` 本身的 metadata/test-existence 后，最终继承策略 OS 例通过；没有新增 OD / notify / 诊断服务或 passwd 正文。

`runtime.externalProfile.state=ready` 仅表示 Native 在启动前施加了该 OS 策略。它不等于已连接、实际 CLI 可用、DNS / TLS 通过或凭据已生成。缺 Native marker、目录或环境不一致时 JS 返回 blocked / unsupported，零 runner / vault / 注册调用；没有宿主环境回退。生产 worker 路径正例明确为 `worker/src/client/worker.mjs`。

## 旧连接与历史

Vesivo 自己的逻辑 `configInstance` 继续参与账号键且保持原值；新的 `externalProfileInstance` 仅标识 owned 存储。它不改变账号键或使旧冻结从新账号预算零起。迁移一次事务内归档旧连接、暂停全局、关闭代理、撤销原授权与策略；用量、reserved / unknown 冻结、任务、记忆、墓碑、UUID、游标和既有消息状态保留。旧 SDK 配置、秘密、未决 attempt 不读取、不迁入、不恢复、不重试。

首次独立登录即使返回同一 app / tenant / user 也停在 awaiting_confirmation。本人确认后才能恢复相同逻辑账号的历史；旧策略仍撤销、代理仍关闭。不同主体保持分隔。新的授权只允许 `acceptIndependentStorage:true`；旧共享同意参数拒绝。

clearConfiguration 在停止并 settle 后清除整个 owned 飞书 profile、本地许可和当前连接，保留逻辑账号身份与本地历史，换 owned profile 标识。eraseAll 另外更换逻辑身份，清除应用历史与归档的 `legacySharedConnection` / `legacySharedConfigInstance`，清空 Node 的 home/config/cache/data/state/tmp/logs/cwd 内容。空运行目录骨架保留，尤其不 unlink 活跃 worker 的 cwd。没有 SDK logout、远端撤权、宿主目录清理、密钥重建或自动登录；失败返回“本地清理未完成”。

另确认旧 `dataDir/lark-config` 也是 Vesivo 原先自己的配置子目录：基线 service 第32行创建并传给 adapter，provisioning 第63行将固定官方 init 定向该处。官方 schema 可保存 appId、userOpenId/userName、DPoP 等元数据及 secret 引用；正常 init 先将密钥存安全存储，配置写引用。没有读取真实旧目录。普通迁移和 clear-only 保留该目录；Node 因隔离规则始终不能读写它。明确 erase 后还须由 Native 对这一固定 owned 子目录作不读正文、不解析引用、不跟随 symlink 目标的删除，不能保留为“全部已清除”。主协调 `5426daa` 已补 Native 窄修，B 独立源审确认它只在后端与 owned 模型/凭据清理都成功后、仅 eraseAll 路径执行；根路径必须规范且非 symlink，目录无跟随删除，其他 entry 只 unlink，最后核消失，错误不会确认全清。此为源审关闭，不把后端单独测试或作者 2 项单元例冒称真实用户 GUI 清除已验收。

## DPoP 与官方 fallback

锁定官方源码为 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`。缓存 3356 份普通文件逐字节匹配归档，无 symlink 或额外文件；归档 SHA-256 为 `c7e764cc8d00187c79869f2098966b31cbc8f38c3fe53d40e7e2d421a54cff91`。这证明本地 archive/tree 一致性，不冒充本轮重新认证远端下载。

- [默认 preferred](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/core/dpop_mode.go) 可在特定失败下改 Bearer；Vesivo 独立连接不接受此退化。
- [官方 config set](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/config/set.go) 对 required 作本地可写/签名探测再保存。Vesivo 使用固定 `config set dpop required`，成功退出后仍须读取 owned config 内容证明 required；不是仅凭文件存在或 exit 0。
- [Darwin 安全存储](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/keychain_darwin.go) 自身支持新的 32 字节 file master、0600 创建和 owned HOME 下加密条目；[软件 signer](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keysigner/signer_software.go) 使用独立软件密钥。这是源码路径依据，尚未运行真实 CLI 证明该 OS 策略下自然 fallback 成功；没有预 seed / 复制宿主 master，也不使用 downgrade 命令。

配置读取使用 O_NOFOLLOW、O_NONBLOCK、打开后普通文件/owner/单链接/权限核对和 256 KiB 上界，FIFO 拒绝不会阻塞。OAuth 前和恢复身份前都核 required。实际身份及 Native 模型入口同时要求 tokenType=DPoP、keyStatus=available、provider=software-file、securityLevel=L3；Bearer、缺密钥、硬件 provider 或不一致状态都不能就绪。软件 DPoP 保留请求绑定，不宣称硬件保护或具备全部 Secure Enclave 安全属性。固定安全失败提示不会自动重试、重建密钥或切 Bearer。

## 最少验证与未完成项

214 项受影响 Node 集合首轮为 206 pass / 8 fail，其中已包含 6 项新后端例；8 项旧 fixture / 期望修正后仅定向 8/8。后续 FIFO 和“迁移后 clear / erase”各新增一例、各定向 1/1。未累加重叠集合为新的全套。Native 3 项目录/环境单元例通过，模型上下文 guard 单例通过；首个错误的合成路径期望和请求快照次序失败均保留。A 独立审查指出并促成 FIFO 与 erase 遗漏修复，其独立收据另行关联。

主协调在正常 macOS 工具权限执行完整继承策略的合成 Node → C 替身例三次，隔离字段均通过，但 DNS 都返回 EAI_NONAME，因此完整 OS case 三次实际 failed。中间无 sandbox 的唯一 DNS 基线成功。它们合计 4 次 getaddrinfo 逻辑操作；不能称 4 个 DNS 包，OS 内部包和重试未观察。零 HTTP / SDK / Keychain。随后同策略纯 lstat 诊断证明 mDNSResponder socket canonical / alias 元数据为 EPERM，resolv 与 owned 对照成功；此诊断没有 DNS、connect 或 Mach lookup，尚不证明唯一根因。项目合成 UDS 随后证明上述三个精确 allow 操作能恢复 stat/connect，且 chmod/unlink/邻接 create 仍拒绝；但真实 DNS socket 窄例外加入后完整 OS 例仍失败。最后只读查询第三次唯一 fixture、再仅同一 PID 的 9 秒 kernel/sandboxd deny 窗口，定位到 /var、/etc 元数据及 notification_center、opendirectoryd.libinfo 等拒绝；日志本身不证明每项是必要依赖，不自动放行，logging/diagnostic 服务保持拒绝。

最终 `eeb4d58` 同一合成 OS target 在主协调正常权限下 1/1 通过，getaddrinfo 成功，原隔离断言保持，测试二进制及 adapter 前后摘要不变。前三次失败完整保留，连同唯一无 sandbox 基线合计 5 次 getaddrinfo 逻辑操作；OS 包数及内部重试仍未知。此成功只证明该平台 DNS 示例和列明隔离条件。真实官方 CLI 的软件 DPoP/file master 自然创建、required 设置/核验、独立 OAuth、TLS，以及新签名产物的 GUI 首连与 API / Codex 真实模型路径均为 not_run。现有真实 API auth 失败与 11200 unknown 冻结不修改。本轮不以静态源码、替身或 capability ready 代称这些真实条件通过。

## 5426daa 窄增量独立审查

B 对主协调固定四文件只读评审，0 实质阻塞，未编译、重跑单元例或 OS 探针。静态展开证明提取 `platform_dns_rules` 后 Node/CLI 对相同受检参数生成的策略字节与 `eeb4d58` 相同。Codex version7 加入同一精确 DNS 规则与 canonical resolver 后，deny-default、宿主配置/历史/指令/skills、额外执行和 loopback IP 拒绝保留。作者新增 C 替身 DNS OS 例 1/1 的首日志摘要独立核对；本轮相关逻辑解析累计为 6，packet 未知。真实 SDK / HTTP / Keychain 仍为 0，不据此关闭真实独立连接。精确源码、模板与清理顺序见 [窄增量独立收据](../../../evidence/phase4/backend/independent-owned-runtime-followup.json)。

## 86701b7 构建 smoke 窄审

B 只读审查 build-only `owned_runtime_plan.rs` 与 self-signed pipeline 的两份源码改动，0 实质阻塞。example 直接复用已审生产模块、只创建新私有数据并返回 plan，不启动 SDK；JS 使用固定 Node V8/内存 SQLite 与 CLI `--version` 两个 argv，显式 owned 环境/cwd、追加网络拒绝、配置 20 秒 timeout，smoke 同步期间 umask077 并在 finally 恢复，失败即停。内签→最终资源 manifest→Native/main 编译→外签与严格最终摘要校验次序保持，helper/数据不入包、不新增 IPC。只读首份 plan 的元数据摘要，未重复编译/语法/metadata检查，未执行 Node/CLI/SDK/网络/Keychain；真实新候选 smoke 仍待构建。详见 [独立构建 smoke 收据](../../../evidence/phase4/backend/independent-isolated-build-smoke.json)。

## b879958 构建驱动前置检查窄审

B 仅只读核固定源码的一处增量，0 实质阻塞。当前 `process.execPath` 调固定 Tauri `build --help`，project env/cwd、20s timeout、1 MiB 输出上界，status 非零或 null 在 createSigningRun / 身份导入之前停止；签名、manifest、封存和产品权限未改。没有重复执行 preflight、语法检查、构建或 SDK；此前两个构建驱动失败及各自 lease 清理仍由主保留。见 [独立驱动前置检查收据](../../../evidence/phase4/backend/independent-build-driver-preflight.json)。
