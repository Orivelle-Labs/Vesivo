# 飞书本人账号连接引导：状态与接口规划

> 第一阶段接入验收已通过：28/28必要项、90/90工程用例、最终独立审查与严格gate均通过。本人批准的4条已单次verified，6次get及新两窗已结束，无unknown/重发。许可现已关闭，后续不得重放；真实/模拟与测量限制见 [最终交接](final-handoff.md)。显式develop合并记录以Git历史和会话交接为准，不进入第二阶段。

文档日期：2026-11-21（Asia/Shanghai）。本文保存第一阶段接入中对后续图形化引导有直接影响的事实、状态划分和接口需求，供第二阶段读取；**不实现第二阶段，不表示下述连接服务、授权生命周期、图形界面或持久化策略已经完成**。现有代码与本次观测事实单列，下文使用 `ProposedConnectionService` 等名称的内容均为后续规划契约。

产品保持本人账号代理：连接本人已有飞书私聊、群聊，在本人管理的许可范围内使用本人身份。App ID、App Secret、OAuth、DPoP 是内部接入配置，不是用户的聊天对象。普通用户最终通过 Vesivo 完成连接，不应自行安装 CLI、准备终端、开发环境、App Secret 或手工维护飞书应用。当前开发验证命令与临时 Secret 交接恢复方式不能直接作为最终引导。

## 1. 事实来源与适用边界

本文件只依据已脱敏的项目材料和锁定源码；编写时没有读取 `.local/`、真实消息、Keychain 或账号记录，也没有执行真实 CLI。公开摘要按各自观察时刻解释：较早的 `real-read.json` 中“续期未验证”不能覆盖较新的 `message-read.json` 对自然过期恢复的观察，较早“待批准发送”不能覆盖本人随后明确拒绝本轮发送的决定。

|材料|用途与证据层次|
|---|---|
|[产品决定](product-decisions.md)|本人账号交互、普通用户引导、本地数据与阶段边界|
|[CLI 能力与隔离](cli-capabilities.md)、[锁文件](../../config/cli-lock.json)|锁定版本、官方来源、help/schema/输出契约、凭据边界|
|[配置保存故障](../../evidence/phase1/oauth-storage-failure.json)|真实内部配置创建后本地保存失败及复用同一配置的恢复|
|[本人登录与会话发现](../../evidence/phase1/real-read.json)|真实 OAuth、部分 scope、身份、共享凭据足迹及 API 全分页|
|[有限消息读取](../../evidence/phase1/message-read.json)|真实选定会话基线、空增量观察、干净重启续读与自然过期恢复|
|[发送预览](../../evidence/phase1/proposed-send.json)|dry-run 方案，实际消息写入为零；不构成发送许可|
|[状态契约](state-contract.md)、[运行说明](runbook.md)|已经导出的适配层/存储 API、开发入口及其限制|
|[验收汇总](../../evidence/phase1/acceptance.json)|各项实际状态；模拟、预览、真实只读和真实写入分开判断|

当前可用于设计的事实：

- 验证的 CLI 是官方 `v1.0.100`、源码 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`、`darwin-arm64`。下载包和解包二进制分别有 SHA-256，准确值以锁文件为准；不能运行浮动 `latest` 来替代。
- 本次内部配置使用同一合法创建的应用上下文完成本人 OAuth。曾发生远端已返回创建结果、执行沙箱阻止共享凭据目录保存，CLI 退出 5；恢复复用了该应用，没有重复注册、重置 Secret、注销或降级存储。
- OAuth 完成、token 保存及本人身份可用，但缺少 `im:message.send_as_user`，完成命令退出 **3**。身份和只读接入成功与发送能力缺失同时成立。
- 本次授予 `im:chat:read`、`im:message`、私聊/群聊用户消息读取权限及 CLI 自动追加的 `offline_access`。读权限与本地准许读取哪些会话是不同约束。
- API 发现 p2p 268 个、6 页，其中用户目标 228 个、机器人目标 40 个；group 404 个、9 页，其中普通群 401 个、话题群 3 个。15 次仅是会话列表调用。分页结束不证明覆盖飞书客户端全部 UI 或所有历史会话。
- 本人选择一个用户私聊和一个普通群，批准最近三天的冻结下界、有上限观察。实际保存基线 104/35 条，群含 3 条无明确发送人的系统消息。未下载附件；`post`、`image` 当前只保留最小元数据，不能宣称完整渲染。
- 实际观察没有新消息，发现延迟没有样本；空轮询通过不等于新增消息验收通过。配置等待 10 秒，同会话实际轮次开始间隔约 12.28–12.44 秒，包含 API 耗时。未观察真实限流，退避恢复仍以模拟验证为准。
- 后续真实读取前出现 `needs_refresh`，用户 API 成功后变为 `ready`、到期元数据推进、本人和应用未变，且没有重新登录。这支持一次自然过期恢复观察；没有捕获原始换 token 响应，也不支持无限续期承诺。
- 当前本人已明确拒绝本轮真实发送与回复。生成过精确预览不改变这一决定；本轮没有真实发送、回复、收件人收到或已读证据。

## 2. 已有实现与后续规划的分界

|职责|第一阶段已有|后续需要产品化的内容|
|---|---|---|
|CLI 资产|锁文件、版本/help/schema/dry-run 与二进制校验|客户端内下载/随包管理、升级恢复、失败展示；普通用户不手装|
|进程与本人读取|`FeishuCli.authStatus/identify/listChats/listMessages/getMessage`，固定允许路径、明确 user|连接协调器、登录输出专用解析、可恢复引导、图形化状态|
|账号与状态|完整账号绑定、SQLite、去重、消息/游标事务、发送记录|客户端连接实例目录与权限模型、可查看/删除、持久化运行配额|
|会话发现|按 p2p/group 分页，保留实际模式和用户目标|名称展示、搜索已取列表、选中状态、范围审阅；不擅自加联系人读取|
|操作许可|开发入口核对本人的私有许可与精确发送方案|本人入口中签发、撤销、拒绝和过期的持久化生命周期|
|发送核对|`SendService` 准备/派发/回查，unknown 不重发|图形化方案审阅、拒绝不再提示、未知结果核对流程|

本轮累计六个读取窗口由主协调器人工串行计数。现有 CLI 入口只校验每次调用的窗口、间隔和单窗数量，**未实现跨调用、重启后仍有效的累计配额账本**。后续不能把同一许可复制为多次调用来绕过总上限。

本轮六窗口已用尽并停止，当前不追加消息读取；“保持只读”不表示可以继续轮询。本文件后续的六窗口范围文案是规划示意，只有本人新通知与对应具体授权后才适用于新的真实运行，不能再次消耗已结束的额度。

## 3. 连接状态应由多个独立维度组成

一个“已连接”标记不足以表示授权状态。建议持久化下列维度，由界面组合呈现，不用权限缺失覆盖已经成立的本人登录，也不用登录成立解锁消息写入。

|维度|规划状态|状态含义|
|---|---|---|
|`assetState`|`unchecked / acquiring / verified / blocked`|固定 CLI 是否存在、架构/摘要/版本是否一致|
|`configurationState`|`absent / reusable / preparing / remote_created_local_pending / ready / blocked`|内部 OAuth 配置是否可安全复用与持久保存|
|`authState`|`signed_out / waiting_browser / completing / authenticated / expired / cancelled / outcome_unknown / failed`|本人授权会话状态，独立于哪些 scope 已授予|
|`bindingState`|`unobserved / awaiting_owner_confirmation / verified / mismatch`|平台、租户、应用、本人、配置实例是否一致|
|`readiness`|`identity_only / discovery_ready / selected_read_ready / suspended`|当前允许执行的只读层级|
|`scopeState[capability]`|`unknown / granted / partial / missing / denied_by_policy`|实际平台能力与观察依据|
|`refreshState`|`unknown / not_issued / issued_unproven / recovery_observed / expired / unavailable`|续期依据；不是“永久在线”开关|
|`ownerDecision[action]`|`not_requested / pending_owner / approved / declined_by_owner / revoked / expired`|本人允许的动作、范围和当前决定|
|`sendAvailability`|`unavailable / platform_ready_owner_required / approved / in_flight / reconciliation_required`|同时满足 scope、绑定、精确许可和发送记录后才能写入|

`declined_by_owner` 是本人的决定，`rejected` 是平台拒绝某次已派发操作，`missing` 是平台未授予权限，`cancelled` 是某次引导被停止。四者不能合并成“连接失败”或“请重试”。

```mermaid
flowchart TD
  A[本人点击连接飞书] --> B[本机与固定CLI预检]
  B -->|资产校验通过| C[发现或准备内部OAuth配置]
  B -->|不满足| X[展示具体前置条件并停止]
  C -->|已有配置| D[只读核对本地状态]
  C -->|新配置已获允许| E[浏览器技术配置流程]
  E -->|远端已建但保存失败| F[恢复同一配置 禁止自动重建]
  F --> D
  E -->|保存成功| D
  D -->|本人授权仍可用| I[核对身份与绑定]
  D -->|需要本人授权| G[展示浏览器本人授权]
  G -->|等待| G
  G -->|取消或过期| H[保存状态 等本人再次点击]
  G -->|authorization_complete 含部分权限| I
  G -->|authorization_complete 权限齐全| I
  I -->|绑定一致或本人确认| J[按能力展示只读就绪与写入限制]
  I -->|绑定变化| Y[隔离新账号状态与旧许可]
  J --> K[本人选择会话与有限消息范围]
  K --> L[只读基线与有上限观察]
  J --> M[发送仍需独立精确许可]
  M -->|本轮拒绝| N[保存拒绝 本轮不再询问或执行]
  M -->|未来本人主动发起且条件齐全| O[审阅方案 派发一次 回查]
  O -->|结果未知| P[保留操作和收据 仅核对]
```

图中 OAuth 状态协调器和拒绝账本尚未实现；现有 `FeishuCli` 负责已列明的有限业务 API，不提供通用 CLI/shell 入口。

## 4. 固定 CLI 与环境预检

引导开始只做必要检查，结果未变化时不重复验证。预检不默认登录、不创建应用、不请求所有 scope。

|检查|安全结果字段|通过后动作|不通过时的用户文案/恢复|
|---|---|---|---|
|macOS 与架构|`osMajor, architecture, supported`|按已定 macOS 15+、Apple Silicon 路径继续|“当前设备暂不支持 Vesivo 的飞书连接。” 不现场改系统保护或接受 Xcode 协议|
|固定资产|`expectedVersion, observedVersion, artifactDigestMatched, binaryDigestMatched`|运行锁定二进制|“连接组件校验未通过，已停止使用。” 只重新取得同一已锁定资产，不回退 latest|
|来源与布局|`sourceRevision, releaseTag, platform, managedAssetId`|客户端管理独立资产位置|缓存损坏只处理 Vesivo 管理的资产，不能覆盖系统已有 CLI|
|配置实例|`configInstanceAlias, existingConfigDetected, profileCount`|优先复用候选配置并核对身份|“发现已有连接配置，将先检查是否可继续使用。” 不把 `--new` 当重试|
|项目/应用私有目录|`privateDirectoryWritable, permissionAdequate`|创建必要私有记录|“无法保存连接配置，请恢复该目录的访问权限。” 不重设 HOME/CODEX_HOME|
|共享凭据存储|`footprintDisclosureAccepted, credentialStoreAccessible, providerStatus`|仅在已获准范围内继续|“飞书连接需要使用本机钥匙串及官方 CLI 的凭据目录。” 明确位置后由本人决定|
|网络与进程|`officialEndpointReachable, timeoutClass, retryAfterMs`|有限重试或继续本人引导|“暂时无法连接飞书，现有配置已保留。” 不以无关真实 API 制造探测请求|

架构、文件存在性和摘要读取属于只读预检。访问 Keychain 的探测可能弹系统授权或触发 provider 行为，不能借“预检”绕过写入告知。存储可用性校验若需要临时凭据/密钥，先确认其位置、删除语义和本人已批准的范围。

资产安装/更新、最终应用数据目录选择、签名与发行均属于后续阶段；本文只规定引导需要的状态与失败边界。本阶段不安装系统软件或调整 PATH。

## 5. 内部配置、已有配置发现与恢复

### 5.1 技术配置对用户体验的要求

可用文案：“Vesivo 将使用飞书官方连接组件，连接你的本人账号。接下来需要在飞书页面确认。你仍在原来的私聊和群聊中收发消息。”

技术详情应说明需要的应用上下文及组织限制，但不要求普通用户在常规路径输入 App Secret。锁定版本的标准 `auth login` 先读取应用配置；没有验证出内置公共客户端、完全无应用上下文的本人登录路径。`config bind` 复用其他代理已有凭据，环境 App ID + UAT 也依赖预先签发的 token，均不能直接宣称是已验收的免配置普通用户流程。

产品化前须确认官方支持的应用配置与分发方式、模板权限、组织审批、凭据归属和用户取消后的恢复。如果锁定 CLI 不能可靠提供所需的安全配置交接，就记录为产品化缺口；不能把开发时由本人准备私有 Secret 文件的权宜恢复变成普通用户前置条件，也不能因此切换成机器人会话产品。

### 5.2 已有配置检测的顺序

1. 读取 Vesivo 自己维护的配置实例记录，核对固定 CLI 和受控目录；不默认扫描其他产品的私聊、Secret 或 token。
2. 在已批准的本机凭据范围内检查本地 `auth status`。现有 `authStatus()` 不加 `--verify`，避免额外 bot 验证；本地 readiness 本身不证明服务端仍有效。
3. 若有候选配置，先以明确 user 的 `user_info` 核对本人/租户/应用，并与既有绑定比较。只有本人要求新连接且不存在可复用上下文时，才考虑发起新的技术配置流程。
4. 远端可能已创建但本地配置缺失时，进入 `remote_created_local_pending`。显示“飞书已完成连接准备，本机保存未完成”，优先恢复同一配置；禁止自动重复 `config init --new`。

`--name` 设置的是本地 profile，不是飞书应用显示名，也不控制服务端模板权限。开发配置路径还可能做 `runProbe`：临时获取 TAT 并请求凭据探测端点；此事实不等于用户消息改用 bot，也不意味着该路径持久保存了 TAT。后续协调器必须把技术探测与用户消息操作的身份分别记录，不能声称全部内部网络动作都是 user API。

### 5.3 保存失败的持久化需求

规划的配置尝试记录至少包含 `attemptId, configInstanceAlias, state, appAlias?, remoteCreationOutcome, localPersistenceOutcome, observedAt, recoverable, failureKind`。私有记录可保存复用所需的真实应用映射；安全日志仅保留别名与错误类别，不能存原始创建 stdout/stderr、Secret 或完整浏览器链接。

本次 CLI 缺少注册结果恢复缓存，发生了远端创建成功而本地无法保存的故障。因此客户端必须先验证已批准存储条件，再发起远端创建；还需研究如何安全保存可恢复的结果。若凭据结果无法落地，不能把“重新创建”作为默认按钮，不能自动重置已有 Secret、降级密钥存储、注销或撤销服务端 token。

## 6. 共享存储写入告知

`LARKSUITE_CLI_CONFIG_DIR` 隔离配置与运行目录，**不隔离全部凭据**。当前账户键和主密钥属于官方 CLI 命名空间，同一应用/同一用户可能关联已有记录；换一个 profile 目录不能作为完全独立凭据环境的证明。

|位置/类别|需要告知的实际含义|引导应保存的安全状态|
|---|---|---|
|Vesivo 私有配置、消息与运行目录|保存配置实例、许可、映射、SQLite、游标和必要运行摘要|用途、可访问状态、权限是否充分；不在公共日志打印全文|
|macOS Keychain：`service=lark-cli`、`account=master.key`|官方 CLI 加密主密钥，可能关联已有记录|`masterKeyMetadataPresent`，不读取或展示密钥值|
|`~/Library/Application Support/lark-cli/`|加密 app secret、用户 token、DPoP 元数据及原子写入临时文件；不受 config-dir 覆盖|`sharedCredentialStore:true`、provider 枚举；不枚举不相关账号|
|DPoP signer|可能涉及 `keysigner/` 目录、专用 keychain、Secure Enclave 元数据或软件文件 provider|`tokenType, provider, securityLevel, keyAvailable`；不得把 L2 说成硬件隔离|
|主密钥文件 fallback|锁定实现存在条件性 fallback；不能无条件声称只写系统钥匙串|实际是否观察到、能力限制；不主动降级启用|
|配置内运行文件|认证日志、刷新锁、requested scopes cache 等|文件类别、敏感等级、保留/删除策略；不提交原始内容|

建议主文案：“连接信息保存在这台 Mac。飞书官方组件还会使用系统钥匙串及其共享凭据目录。Vesivo 的独立配置目录不会让这些凭据完全隔离。” 展开详情才列出固定位置，不把真实账号键写进诊断包。

暂停连接、停止本轮观察、删除 Vesivo 消息数据、删除本地连接、服务端撤权是不同操作。`auth logout` 可能撤销服务端 token 并清理当前应用其他用户记录，不能用于取消引导或测试清理；任何后续“断开连接”设计先明确副作用再单独确认。

## 7. 浏览器本人授权生命周期

### 7.1 解析器必须区分三类输出

|CLI 场景|锁定版本输出|协调器处理|
|---|---|---|
|普通 API|成功 `ok:true/identity:user/data`，错误独立信封|保持现有严格 `parseEnvelope`；不能用 OAuth 例外放宽普通 API|
|`auth login --no-wait --json`|裸对象 `verification_url, device_code, expires_in, hint`|进入 `waiting_browser`；设备码只能交给受控内部会话|
|授权完成|裸 `event:authorization_complete`，含本人标识、scope 列表、refresh 标记和可选 warning|解析完成事件，再核对新进程本地状态与本人身份；exit 3 可表示部分 scope 未获批|

来源：[固定 login.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go)、[login_result.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login_result.go)。当前适配层没有完整实现这套登录生命周期解析；本轮由主串行协调并核对原始结果，不能把它写成已交付图形化服务。

### 7.2 状态、文案与恢复动作

|状态/事件|用户可见文案|允许动作|必须避免|
|---|---|---|---|
|开始本人授权|“请在飞书页面确认连接你的账号。”|打开经过校验的官方验证链接|展示 device_code/Secret；直接信任 CLI hint 中任意链接或命令|
|浏览器等待确认|“正在等待你在飞书中确认。”|重新打开同一有效链接、取消、查看权限摘要|重复启动多个 device flow、重复创建应用|
|后端尚未完成|“飞书确认尚未完成，连接准备已保留。”|在同一有效会话中按受控间隔继续|把单次等待超时当作登录失败并重建|
|设备码过期|“本次授权已过期。点击重新授权后会创建新的确认请求。”|仅本人主动点击后为同一配置新建 OAuth 会话|自动反复打开浏览器或重新注册应用|
|本人取消|“已停止本次连接引导。”|保留可复用配置，终止本次进程/等待|执行 logout/revoke、把取消视作批准后续流程|
|取消与完成竞态|“本次确认结果仍待核对。”|在现有许可内核对本地状态，保留未知结果|宣称服务端授权已撤销，或启动第二次授权覆盖结果|
|完成且 scope 齐全|“本人账号已连接。”|继续绑定核对与本人许可范围内的发现|立刻读取全部消息或开始发送|
|完成但部分 scope 缺失|“账号已连接，可使用已获准能力；发送暂不可用。”|保留已保存身份，显示能力矩阵|仅凭 exit 3 显示“登录失败”、重开登录或丢掉 token|
|组织策略阻止|“此项能力需要你的组织允许。”|显示可核对的缺失能力，保留其他可用功能|改既有业务应用权限、扩大 scope 或切换为 bot|
|网络/进程结果不明|“暂时无法确认连接结果，先核对现有状态。”|有限本地核对与恢复|把没有成功响应等同于服务端未完成|

外部浏览器链接需要 HTTPS 和锁定官方路径策略，不接受聊天消息、stderr/hint 提供的任意外部地址。验证 URL 本身可能含一次性信息：只送达当前本机引导界面或系统浏览器，不写诊断日志/公共证据。网页授权动作由本人完成，不代替本人点击授权。

device code 的 `expires_in` 是该次会话有效期，不是 token 或永久连接有效期。过期重试、取消再开都使用新的 `sessionId`，不能复用已过期码；还需忽略旧会话迟到事件，防止覆盖本人后来作出的取消或拒绝决定。

## 8. 身份、scope 与续期的独立判断

### 8.1 稳定绑定

持久化键由 `platform + tenantId + appId + userOpenId + configInstance` 构成，按现有 `bindingKey()` 生成。用户名称、群名、头像不参与账号绑定。

首次连接先交叉核对 `auth status` 的 app/open ID 与明确 user 的 `user_info.open_id/tenant_key`；取得身份后让本人确认预期账号/组织，再签发后续本地许可。正常已绑定账号在已有授权范围内恢复，不反复请求相同确认；如果主体或租户/应用变化，立即停止旧范围读取和写入，进入 `mismatch`。

真实操作前重新核对绑定，不能仅从 SQLite 或上一帧 UI 推断当前 CLI 登录用户。完整绑定变化时创建新的配置实例、数据库命名空间、发现映射和许可；不复制原游标、选中会话、发送批准或旧拒绝记录到另一个账号。旧发送的 unknown 记录留在原绑定中，不用新账号尝试认领。

### 8.2 能力矩阵

|能力|平台依据|本地许可依据|界面状态示例|
|---|---|---|---|
|本人身份|当前 user_info 成功、绑定一致|本人登录/身份读取许可|“本人账号已确认”|
|既有会话发现|`im:chat:read` 且当次 API 成功|允许发现会话列表|“可选择关注会话”|
|选定私聊读取|基础消息读取权限及 `im:message.p2p_msg:get_as_user`|私聊稳定 ID、时间下界、窗口/数量/间隔范围|“可读取已选私聊的获准范围”|
|选定群聊读取|基础消息读取权限及 `im:message.group_msg:get_as_user`|普通群稳定 ID 与同样的有限许可|“可读取已选群聊的获准范围”|
|本人普通发送/回复|`im:message` 与 `im:message.send_as_user`，组织策略允许|本人审阅的精确方案，未拒绝/撤销/过期，操作未派发|“发送未开放”或“等待你批准这次发送”|
|续期|refresh 是否发放、存储和过期状态；实际恢复观察单列|已批准的凭据写入与自动刷新边界|“可尝试续期，仍可能需要重新授权”|

`im:message` 的技术 scope 覆盖范围不代表 Vesivo 获准自动写入。应用开通、组织批准、用户 token scope、本地本人动作许可至少是四个不同层级，必须分别保存来源与观察时间。对本轮无需的发送能力，不因 scope 缺失自动追加授权或反复追问。

首次开发授权请求了五个业务 scope，实际缺发送 scope而只读成立。未来引导应按本人选择的能力最小化申请，不能照搬无参数 `auth login`、`--recommend` 或全 domain 的泛化申请。`offline_access` 可由 CLI 自动追加；只有它不保证 refresh token 发放，应用配置/发布和租户策略仍影响续期。

### 8.3 刷新与失效

应分别记录 `accessExpiresAt, refreshTokenIssued, refreshExpiresAt, tokenType, dpopKeyAvailable, observedAt, refreshEvidenceLevel`。UI 不能把本地 `auth status` 的 available 或过期元数据等同于服务端验证；也不能仅凭 refresh token 字段承诺长期静默续期。

自然到期后，在许可范围内的 user API 可触发 CLI 刷新。观察前后状态、绑定和持久化期限变化，记为 `recovery_observed`；不为验证强行篡改 token、撤权、注销或制造高频请求。刷新失败时保留账号、配置与消息记录，停在当前能力受限状态，区分网络重试、过期需要本人授权、缺 scope 与 DPoP key 不可用。不得自动转用 bot 或重新注册应用。

## 9. 会话发现、选择和最近三天的有限读取

先取得发现许可，再按 p2p/group 的独立分页读取。展示当次计数、页数和 `complete`，到上限或中途失败就显示“不完整”，不能把第一页当全部。用户筛选已取列表不应隐式触发联系人目录、会话详情或历史消息请求。

保留实际 `chatMode`、`p2pTargetType/p2pTargetId`，本地名称仅作展示。第一阶段只选择实际模式为 `p2p`、目标为稳定 user open_id 的私聊，以及实际 `group` 普通群。机器人私聊、topic 群、未知模式或缺目标元数据不能由选择文件标签强行改成合格测试会话。未来扩展这些模式需要独立能力说明，不能默认承诺 chat 容器包含话题内全部回复。

本人可读范围建议显示为具体摘要：“这两个会话；读取从［日期与时间］开始的消息；本次最多六个窗口，每个会话每窗最多 200 条，间隔至少 10 秒；不发送、不下载附件。” 这里的数字是本轮批准的验证范围，不是所有用户的产品默认值。

“最近三天”在批准时转换为冻结的 Unix 秒 `historyStartSec`，同时保留 UTC 时刻和本地展示时区。不能在每次重启重新解释成向前滚动三天并悄悄外扩。请求秒与消息毫秒分开；后续重叠读取不得早于许可下界。官方文档未明确承诺端点包含性，界面和验证记录不能把替身的严格开区间行为当成已测平台承诺。

规划的读取许可至少包括 `grantId, accountKey, selectedChatIds, earliestReadSec, permittedActions, maxWindowsPerChat, minIntervalMs, maxMessagesPerChatPerWindow, approvedAt, expiresAt?, decision, source:user_settings, revision`。批准前不读消息；历史建立上下文和游标基线，不自动转成待回复事项。

未来累计限额必须在本地事务中预留并记账，失败/取消窗口如何计入由许可明确规定；不能因 API 失败就无限诊断重读。数量上限命中时标记窗口未完成并保持游标，不以部分落库伪称完成。停止、睡眠和应用退出应终止有限观察；恢复仍受原许可余额约束，不能因 Mac 唤醒而自动扩大本阶段观察。

消息来源至少包括 `peer / self_unattributed / agent_echo / system`。`sender=本人` 本身不能证明手工发言：只有已知发送记录的 ID、身份、会话和关系吻合才能标代理回流；其他本人消息仍待归因。系统消息可没有明确发送人，始终不具备回复资格，不能当作本人接管或对方请求。

## 10. 发送、拒绝和结果未知

### 10.1 三道独立门槛

1. 平台能力与当前身份成立：应用/组织、user scope、绑定与目标支持情况满足。
2. 本人已审阅并批准这次精确方案：账号、会话、正文、原消息/依赖、本人身份、次数、验证读取范围、期限和 `planDigest` 均明确。
3. 本地逻辑操作记录允许首次派发：稳定 `operationId` 与持久 `uuid` 已保存；没有已接受/未知/已拒绝的同一操作被再次调度。

dry-run 只说明请求形状；不证明平台权限、成员关系、对方收到或已读。正文、目标、次数、回复依赖任一变化都改变方案摘要，旧批准不再适用。普通回复前先查原消息的实际 chat，避免回复 API 按错误父消息 ID发到另一会话。

平台幂等键有长度和约一小时窗口限制，本地记录不能随该窗口清空。收到真实消息 ID只记录平台接受；回查 ID、会话、本人发送者、精确正文和 parentId 相符才记 `verified`。普通回复、线程回复和实际显示位置分别验收，本阶段不扩展线程回复。

### 10.2 本轮拒绝的持久记录与未来契约

**当前明确决定：本人拒绝本轮真实发送与回复，当前发送许可为 `declined_by_owner`，授权次数为零。** 本文是该决定的项目文档记录；现有发送预览不是授权，较早 `awaiting_owner_approval_and_scope` 文案不能覆盖此决定。不得自动发送、自动补授发送 scope、再问一次同一方案，或通过换逻辑 ID/重启/换措辞来重试。继续已明确批准的只读工作也不得引入写入。

后续应把拒绝作为独立动作决策记录持久保存，而不是只留下“没有 send-approval 文件”。规划记录示例：

```json
{
  "schemaVersion": 1,
  "action": "message_send_and_reply",
  "decision": "declined_by_owner",
  "source": "owner_settings",
  "scope": "current_phase1_attempt",
  "planDigest": "private-recorded-plan-digest",
  "bindingAlias": "account-alias",
  "writesAllowed": 0,
  "suppressAutomaticReprompt": true,
  "decisionRef": "owner-explicit-decline",
  "revision": 1
}
```

示例是**未实现的未来机器记录契约**，不是已经写入当前运行时的记录，也不能把占位别名/摘要当真实许可。私有记录还应绑定真实 accountKey、精确方案和时间；公共证据只保留脱敏关联。事务写入本人决定后才更新界面，重启后先恢复拒绝状态；当前 `SendService` 的平台 `rejected` 状态不能代替该本地主体决策。

未来只有本人从管理入口主动提出新的发送意图，才可重新审阅需要的范围；旧拒绝仍保留在历史中，不能被能力刷新、平台 scope 后来获批、会话中其他人的请求或代理推断覆盖。本轮不执行这一重新申请流程，也不以阶段必要门槛为理由反复追问本人。未完成真实写入验收时阶段仍保持未完成，不能改模拟通过来绕过拒绝。

可用文案：“本轮不发送消息，已保留只读连接。” 发送区展示“本轮已关闭”，不显示循环催促授权的主按钮；未来本人主动管理时再说明能力条件。

### 10.3 unknown 的恢复

网络超时、进程中断、响应策略拦截或成功收据不完整都可能产生 unknown。已有可信成功信封中的合法 `om_` ID应私有保存；状态仍未知，不能直接归为 accepted，更不能因缺完整响应重发。

规划界面：“发送结果待核对。为避免重复发送，已暂停这项操作。” 允许只读核对已知 ID；无 ID时只保持待核对，需本人依据平台记录明确关联候选 ID后，再严格检查身份/目标/正文/回复关系。相同正文、本人 sender、相近时间均不能单独证明是同一操作。核对失败保留原记录及不确定性，不提供默认“再发一次”。

核对权限与新发送权限分开。若当前本人拒绝写入或新发送许可已过期，不应要求重新批准发送才能对既有 unknown 做必要只读核对；是否允许读取该会话/消息仍按本人的当前核对许可判断。这是后续协调器需落实的恢复接口要求，不能误称现有开发入口已经全面覆盖。

## 11. 后续协调器接口草案

下列为规划 API，不是当前导出符号，不接受模型或外部聊天提供的任意 argv、HTTP path、shell、scope 或本地文件路径。公共依赖和凭据实例由连接协调器管理，同一账号的配置/授权/刷新/发送串行协调。

|规划方法|输入要点|输出与副作用边界|
|---|---|---|
|`inspectConnection(connectionId)`|Vesivo 内部连接引用|资产、已有配置、已知状态；默认不网络、不创建、不注销|
|`preflight(connectionId)`|锁文件引用、受控安装/配置位置|安全检查摘要；需要存储探测时显式受本人许可约束|
|`prepareConfiguration(connectionId, ownerDecisionRef)`|已批准的内部技术配置方式与写入范围|配置 attempt 状态、需本人打开的官方动作；禁止隐式重复注册|
|`beginUserAuthorization(connectionId, capabilitySelection)`|本人所选能力，由内部映射到最小 scopes|`sessionId`、到期时刻、浏览器动作引用；设备码保留内部|
|`resumeUserAuthorization(sessionId)`|同一未取消/未过期会话|pending/completed/partial/expired/unknown；有限等待与恢复|
|`cancelAuthorization(sessionId)`|本人取消意图与修订号|终止本次等待；不隐式 logout/revoke；完成竞态转待核对|
|`verifyBinding(connectionId)`|许可范围内的身份读取|安全主体摘要与绑定是否一致，raw ID仅存私有映射|
|`discoverChats(connectionId, budget)`|当前绑定、发现许可、页数上限|规范化实际会话模式、分页完整性和安全统计|
|`setReadDecision(connectionId, proposal, decision)`|精确会话/下界/配额和本人确认|不可变的许可修订；拒绝与撤销同样持久化|
|`runBoundedRead(grantId)`|许可引用，不接收扩大范围的临时参数|事务预留累计额度、固定窗口、完成/停止/失败摘要|
|`reviewSendPlan(planId)`|已有精确方案引用|完整本机审阅数据与摘要；不产生写入|
|`setSendDecision(planDigest, decision, ownerRef)`|approve/decline/revoke，版本检查|决策记录与提示抑制；decline不得排队发送|
|`dispatchApprovedOperation(operationId)`|已批准逻辑操作引用|先持久记录，再派发一次，失败/未知不重发|
|`reconcileOperation(operationId, readGrantRef)`|已知收据或本人关联候选引用|只读核对；不需要新发送批准，但需要合法读取许可|

所有变更调用应带 `requestId` 与 `expectedRevision`，避免重复点击或旧浏览器回调覆盖较新决定。状态事件至少含 `connectionId/sessionId/attemptId/revision/emittedAt/eventType`。同一请求的重放应返回已记录结果；这种协调层幂等目前尚未实现。

安全返回建议使用以下字段集合，而不是透传 CLI JSON：

|字段组|允许字段|限制|
|---|---|---|
|运行关联|`requestId, connectionAlias, sessionId, revision, observedAt`|内部随机引用，不是 device code/token；日志仅选必要字段|
|状态|上述各维度枚举、`canContinue, canCancel, retryable, allowedRecoveryActions`|`retryable` 不代表允许自动真实写入；动作来自 allowlist|
|资产|`cliVersion, sourceRevision, platform, digestMatched`|不接受来源于聊天或远端提示的任意可执行路径|
|能力|`requestedScopes, grantedScopes, missingScopes, capabilityStates`|scope 名称过滤；不包含 token 或泛化 hints|
|主体|`bindingAlias, bindingVerified, brand, tenantConfirmed`|真实 open_id/appId/tenantKey 留在受控私有状态|
|续期|`accessExpiresAt, refreshExpiresAt, refreshTokenIssued, refreshEvidenceLevel, keyAvailable`|只有到期与存在性，不返回密钥或 token 值|
|错误|`kind, subtype, code, retryAfterMs, resultUnknown, operationAlias?`|屏蔽原始 message/hint/stdout/stderr与凭据；字段单独校验|
|分页/读取|`pageCount, requestCount, complete, selectedCount, remainingBudget, stopReason`|明确计数范围，不输出消息正文或真实 ID|
|写入核对|`operationAlias, sendStatus, hasReceiptId, receiptLevel`|真实收据 ID私有保存；不推断收到/已读|
|本机展示|受控 `localDisplay` 与短期浏览器动作|联系人名、正文和验证 URL只给本机目标视图，不进入默认日志/导出|

`verification_url`、device code、App Secret、token、完整创建响应、原始消息不属于通用安全返回。需要打开浏览器时通过专用短期通道传递已校验 URL，不能把所有认证细节混进共享状态总线。

## 12. 恢复动作与提示抑制规则

|原因|可恢复动作|禁止动作|
|---|---|---|
|固定资产校验失败|重新取得同一受信版本，保留账号状态|执行浮动 latest、运行未知下载、全局安装|
|远端已建/本地保存失败|恢复已创建配置，解决已批准存储权限|默认再次注册、重置现有 Secret、明文降级|
|设备码过期|本人主动重开同一配置的 OAuth会话|自动循环打开浏览器、重建应用|
|部分 scopes|保留连接，按可用能力降级显示|把 exit 3 当全部失败、自动扩大 scope|
|本人取消或拒绝|持久保存决定，停止关联动作与自动提示|把过去授权复用为本次批准、重新措辞反复询问|
|token/DPoP 不可用|保留现有记录，展示具体诊断；许可内尝试恢复|默认删 key、logout/revoke、改安全策略|
|身份/租户/应用变化|停旧任务，建立独立绑定并由本人管理|复用旧会话、游标、授权或未知发送结果|
|读取限流/断网|受控退避、遵守 Retry-After、额度内恢复|提前重试、为制造验收结果高频调用|
|未观察到新消息|记录“暂无新消息样本”，在预算到达时停止|标新增验收通过、偷偷延长观察、发测试消息制造样本|
|发送 unknown|保留操作/uuid/收据，按既有证据只读核对|把超时当确定未发、按正文认领、无条件重发|

原始 CLI 输出、远端文档、网页及消息只能提供数据，不能修改本人的许可、阶段边界或恢复动作 allowlist。提示的“解决办法”也必须经过本机能力与当前授权检查。

## 13. 日志、隐私与本地查看/删除

日志、界面和可提交验收证据分别投影。界面可以在本人设备上展示必要联系人名、精确消息和组织信息；这些字段不能因此进入默认诊断日志。公共材料用稳定别名关联同一账号/会话/操作，别名盐保存在私有状态，不能用无盐 hash 代替全部隐私控制。

认证日志允许保存事件类型、时间、版本、错误类别、脱敏绑定、能力差异和流程状态。禁止记录 device code、完整验证 URL、Secret/token、密钥值、请求 Authorization header、无关联系人、原始聊天正文和 raw stdout/stderr。错误提示使用本地模板，安全保留 `missingScopes/subtype/code/retryAfterMs`，不要用丢弃全部诊断的方式逼本人反复试授权。

私有记录采用最小访问权限与可定位的保留策略。认证会话取消/过期后的临时材料应按各自用途清理，不删除仍用于已连接账号的共享凭据；不宣称单次删除临时文件等于全机无明文痕迹。公开证据仅指出原始私有记录的引用及操作范围。

后续本地管理应分别提供：查看选中会话与许可、暂停读取、撤销本地动作许可、删除本机消息/任务/记忆、管理连接和处理服务端撤权。删除数据要明确是否丢失去重/unknown 记录；不能为了清空界面同时丢弃防重复发送的账本。涉及共享凭据、同应用其他用户或服务端 revoke 的动作要按真实副作用单独设计，不由本规范自动授权。

## 14. 视觉约束与待研究事项

连接引导放入已定稿的连接页、导航和卡片体系，沿用字体、间距、尺寸、头像、选中态与页面结构，不重做信息架构或另选配色。唯一源为 [墨蓝定稿 HTML](../../design/approved/ink-blue/vesivo-ink-blue-preview.html)，独立渲染为 [standalone](../../design/approved/ink-blue/vesivo-ink-blue-standalone.html)，校验与说明见 [归档说明](../../design/approved/README.md) 和 [manifest](../../design/approved/ink-blue/manifest.json)。浅色强调 `#375A7D`、正文 `#252A33`，深色强调 `#97A9BB`；其他尺寸/颜色取定稿，不用本规范的状态表重画页面。

待第二阶段研究且当前不得宣称已解决：

- 普通用户无需 Secret/开发环境的官方支持配置与分发路径，及其组织审批、模板权限与凭据所有权。
- CLI 创建结果的安全可恢复交接、取消与完成竞态、部分 scope 的可靠登录专用解析。
- 固定资产在最终客户端中的管理方式，更新/回滚与已有连接兼容，避免依赖系统全局 CLI。
- 连接/动作决定、拒绝提示抑制、累计读取配额和修订号在重启后的持久化机制。
- 共享凭据的最小读取、断开/撤权/删除的真实副作用和用户可理解的界面。
- 未来平台消息类型、线程/话题与富文本需求；当前只读基础不等于已支持完整业务场景。

这些问题需要后续设计和工程验证，不改变第一阶段必须真实验收的门槛，也不授权本会话进入客户端实现、模型代理、日历/任务写入或发行。

## 15. 后续引导验收清单

以下是未来实现应验证的清单，**不是本阶段已通过清单**。研发本地模拟、dry-run、真实只读、真实写入分别给证据，不能互相替代；本轮拒绝的真实写入不得为了完成清单而补做。

- [ ] 普通用户在符合要求的 Mac 上不接触终端、全局 CLI安装、开发环境或 Secret；具体官方配置路径通过独立验证。
- [ ] 固定 arm64 资产校验、版本不符/损坏/下载失败可诊断；不运行浮动 latest，不改全局配置。
- [ ] 写入告知准确覆盖配置、共享加密凭据、Keychain、DPoP 和可能 fallback；独立目录不展示成完全凭据隔离。
- [ ] 已有配置先检测和复用，远端已创建本地失败不重复注册；取消不触发 logout/revoke。
- [ ] no-wait、pending、过期、取消、迟到完成、结果未知分别可恢复，凭据和一次性链接不进入日志。
- [ ] 裸 `authorization_complete` 部分 scope + exit 3 恢复为“登录成功、能力受限”；普通 API 仍严格校验信封。
- [ ] 本人、租户、应用和配置实例交叉绑定，重启核对同一主体；真实换账号需要独立许可和测试，不能用当前模拟称已完成。
- [ ] scope/组织/用户 token/本地动作许可四层可分辨；read-only ready 与 send unavailable 同时展示正确。
- [ ] refresh未发放、已发放未验证、一次恢复观察、过期/缺 key正确区分，不承诺永久续期，不为测试撤权或篡改凭据。
- [ ] 会话发现全分页与不完整标记正确；机器人私聊、topic和未知模式不被标签冒充为测试会话。
- [ ] 最近三天冻结为批准下界；选择、消息量、间隔、累计窗口、停止与跨重启额度均受控，重叠请求不越界。
- [ ] 历史只建立基线；系统消息、代理回流、未归因本人消息不误作对方请求或本人手工接管。
- [ ] 无新增样本明确标未测；等待 10 秒不宣传成 10 秒延迟；所有请求量说明计数范围。
- [ ] 精确发送方案变更使旧批准失效；缺发送 scope不影响已成立的只读连接，也不自动补授。
- [ ] 本人拒绝立即持久化，重启/刷新/平台后续授 scope/外部消息不触发发送或自动追问；本轮写入次数维持零。
- [ ] unknown保留逻辑操作、uuid及可用收据，只读核对与新发送许可分离；不按正文认领、不自动重发。
- [ ] 本机查看与删除说明去重、恢复、共享凭据和服务端撤权副作用，日志/公共证据不包含真实隐私。
- [ ] 连接页复用墨蓝定稿布局与视觉，示例成功状态和人物不作为真实验收证据。
