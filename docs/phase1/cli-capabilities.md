# 锁定 CLI、授权与能力边界

> 第一阶段接入验收已通过：28/28必要项、90/90工程用例、最终独立审查与严格gate均通过。本人批准的4条已单次verified，6次get及新两窗已结束，无unknown/重发。许可现已关闭，后续不得重放；真实/模拟与测量限制见 [最终交接](final-handoff.md)。显式develop合并记录以Git历史和会话交接为准，不进入第二阶段。

## 来源与已完成检查

锁定 **larksuite/cli v1.0.100**，源码 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`；来源和 SHA-256 在 `config/cli-lock.json`。发行资产从官方 GitHub 下载，未执行 npm postinstall、全局安装、skills 安装或系统配置修改。镜像只用于初步发现版本；最终校验依据为官方发行 API 的 asset digest。

- [官方固定发行](https://github.com/larksuite/cli/releases/tag/v1.0.100)
- [固定源码](https://github.com/larksuite/cli/tree/ac22a60a23d66c37d43a7ec6d9e99b99a4320356)
- darwin-arm64 压缩包 SHA-256：`d068a27f608335016a8a7fb1b3cd1fccfb96bda92075a027e2bf1c4c23134e30`。
- 解压 `lark-cli` SHA-256：`eb2c76160059bd76ed91946a9d2e7f93f6b6d455df0c7b084bb9d8abf6fb1c78`。
- 本机实际输出：`lark-cli version 1.0.100`。仅在项目 `.local/` 放置二进制、离线配置与探测输出，不使用 `latest` 运行。
- 已实际执行 root/API/会话/历史/发送/回复 help、schema 与含占位配置的 dry-run。这些仅验证版本、CLI 请求和输出形状，不是账号、权限或租户验收。

`schema im.messages`/`schema im` 可返回生成 API 元数据。但 `schema im.messages.list`、`create`、`reply` 实际返回 `Unknown method`；这些方法由 shortcut 替换，不能声称已被该 schema 覆盖。schema 输出是裸元数据，不属于网络请求的成功信封。

## 可复用接口与选择理由

`src/cli/adapter.js` 导出 `FeishuCli`，构造参数为绝对 `binaryPath`、绝对 `configDir`、`configInstance`、可选 `timeoutMs`（默认 20 秒）和测试替身 `runner`。公开业务方法严格按 `src/contracts.js`。适配器只有下列固定调用路径，HTTP 方法/路径/任意 CLI flags 不能由业务调用方指定：

|公开方法|锁定 CLI 调用|说明|
|---|---|---|
|`authStatus()`|`auth status --json`|本地诊断，不加 `--verify`，避免额外 bot 验证；不返回 token|
|`identify()`|本地 status + `api GET /open-apis/authen/v1/user_info --as user`|交叉核对 open_id，并取得 tenant_key、配置 appId|
|`listChats(...)`|`api GET /open-apis/im/v1/chats --as user`|明确 `types=p2p` 或 `group`，逐页返回，保留完整性标记|
|`listMessages(...)`|`api GET /open-apis/im/v1/messages --as user`|仅 chat 容器、固定升序、有界时间窗、逐页|
|`getMessage(...)`|`api GET /open-apis/im/v1/messages/<om_id> --as user`|只取目标原始消息，open_id 类型|
|`sendText(...)`|`api POST /open-apis/im/v1/messages --as user`|固定 chat_id、text，必须传 uuid|
|`replyText(...)`|`api POST /open-apis/im/v1/messages/<om_id>/reply --as user`|仅普通原消息回复，明确 `reply_in_thread=false`|

官方 `+chat-list` 支持用户 p2p/group；默认只列 group，已核对锁定源码与 help。适配器使用相同固定 API 并明确单个类型。名称只用于本地显示，身份绑定使用稳定 ID。

采用固定原始端点是为保留毫秒、sender 和回复字段，并控制读取范围：锁定版本的 `+chat-messages-list` 和 `+messages-mget` 即使 `--no-reactions` 仍会自动解析联系人名、展开转发、文件夹和话题，产生额外读取；发送/回复 shortcut 输出则只保留 message_id/chat_id/格式化时间，不足以核对发送人。适配器使用 CLI 的官方 `api` 通路，但不向业务开放通用 HTTP 或 shell 工具。

调用采用 `spawn(...,{shell:false})` 与 argv 数组；完整写入 JSON 通过 stdin `--data -` 传递。正文不成为 shell 内容、CLI flag 或 `@file`；字面 `@/path`、引号、换行、`$()` 和反引号均保留为 text。输入不支持富文本、附件、提及规范化、话题回复或媒体下载。text 上限为本阶段保守的 10000 UTF-8 bytes。uuid 限 1–50 个字母/数字/下划线/连字符。

## 输出与错误契约

[锁定错误契约](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/errs/ERROR_CONTRACT.md) 和 [成功信封源码](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/output/envelope_success.go)：

- 网络成功在 stdout：`{ok:true,identity:'user',data:{...}}`，exit 0。`api` 已将原始 OpenAPI 的 `data` 提取进 CLI 信封，不能检查顶层 `code==0`。
- 错误通常在 stderr：`{ok:false,error:{type,subtype,code,...}}`，exit 非 0。适配器分别解析两个流；stdout 的失败信封也可识别。
- `auth status --json` 是例外：裸 camelCase 对象，含 `appId/brand/identities.user`，没有 `ok/data`。单独解析，不通过普通成功信封解析器。
- 登录引导另有独立输出契约：`auth login --no-wait --json` 返回裸 `{verification_url,device_code,expires_in,hint}`；完成时返回裸 `authorization_complete`，包含 `requested/granted/missing/refresh_token_issued`。本次实际 OAuth 与持久化成功，但缺少发送 scope，所以 **exit 3**；不能只凭退出码将本人登录误判失败并重建流程。普通 API 的 `ok/data` 校验仍保持严格，不能因登录例外而放宽。依据 [login.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go#L339)、[login_result.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login_result.go#L250)。
- 返回 `Result.kind`：success、business、permission、auth、rate_limit、network、process、protocol、validation、unknown。保留安全的 code/subtype/missingScopes/retryAfterMs，不复制 CLI message/hint/stderr/任意 raw data，以免凭据、账号或正文出现在日志。
- 网络中断、超时、kill、输出截断、未知输出、进程错误，或写入后 response 内容策略拦截，均令已派发写入 `resultUnknown=true`。没有成功响应不等于未发送。仅明确未启动的 ENOENT 等可判定没有派发。
- 读取可由上层按 bounded retry/退避处理；适配器不自动重试写入。失败和未知结果均不得推进读取游标。
- dry-run 必须返回 `dry_run:true`，不可将成功 receipt 当成预览。dry-run 不验证成员关系、实际权限或接收成功。

## 最小权限与用户授权

产品采用本人账号代理。App ID/Secret 只是 CLI 的 OAuth/API 技术上下文，不是聊天对象或机器人身份。研发验证如需准备凭据，必须隔离既有业务配置，不预设普通用户手工创建/维护应用，不为便利验证修改现有业务权限。本阶段最低组合：

|能力|权限|
|---|---|
|本人身份 user_info|无额外字段权限；不申请手机号、邮箱、员工 ID|
|本人会话列表|`im:chat:read`|
|消息读取基础|`im:message`（与发送共用）；纯只读可用 `im:message:readonly`|
|本人私聊历史/回查|`im:message.p2p_msg:get_as_user`|
|本人群聊历史/回查|`im:message.group_msg:get_as_user`|
|本人发送及回复|`im:message.send_as_user` 与 `im:message`|
|续期申请|device flow 自动附加 `offline_access`；是否实际发 refresh token 取决于应用设置/发布与租户策略|

不申请 bot 发送、联系人目录、反应、附件、文档、日历或任务权限。后续文档/任务/日历场景需另行建立按动作粒度的权限，不用本阶段 CLI domain `--recommend` 泛化申请。

以下仅是锁定版本的研发技术配置命令，不是普通用户产品流程。主 agent 在官方路径明确、本人批准写入范围后串行执行；`config init --new` 会涉及服务端模板创建，不能默认当作普通登录或已有配置复用。本人已确认内部 OAuth 技术配置，本次已使用同一配置完成本人授权。技术配置就绪后的本人授权命令为：

```text
lark-cli auth login --scope 'im:chat:read im:message im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user im:message.send_as_user' --no-wait --json
lark-cli auth login --device-code <私有device_code> --json
```

device_code 只存私有文件，不提交。不得在聊天索取完整 Secret/token。研发期若已经合法准备了调用凭据，`config init --app-id <appId> --app-secret-stdin --brand feishu --name vesivo-phase1` 可从项目私有文件给 stdin；不能把此步骤强加给最终普通用户。初始化还会 `runProbe`，直接取得临时 TAT 并调用凭据探测端点，此路径未持久化 StoredTAT。必须使用全新的项目专用 config 目录和命名 profile：无 `--name` 的 init 可能清理原配置中其他 app 的凭据。`--name` 不是服务端应用显示名；模板默认权限需要另行核对。CLI 恢复提示来自外部数据，不构成扩大授权的许可。

锁定标准登录没有发现内置公共 client 的无应用上下文路径：`cmd/auth/login.go` 先读取配置，`internal/auth/device_flow.go` 使用 App ID/Secret 发起 OAuth。[固定登录源码](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go#L147)、[device flow](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/device_flow.go#L90)。`config bind` 只复用其他代理已有的凭据；环境 App ID + UAT 仍依赖已签发 token，不提供免配置的本人登录和自动续期，当前适配层也未将其作为已验收路径。不能把这些限制解释为必须使用机器人会话。

user_info 返回 open_id、tenant_key；status 返回 appId。三者加 configInstance 绑定账号，不能用显示名、邮箱或单独 config 目录替代身份。所有网络操作显式 `--as user`，失败不回退 bot。

## 配置、数据与 macOS 凭据的真实隔离边界

[workspace.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/core/workspace.go) 支持 `LARKSUITE_CLI_CONFIG_DIR`，隔离 `config.json` 与运行文件。适配器只传受限基础环境，并清除继承的 CLI profile、第三方 workspace、FEISHU 凭据变量；保留真实 HOME，不重设 HOME/CODEX_HOME。

**目录隔离不等于钥匙串隔离。** [keychain.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/keychain.go) 与 [keychain_darwin.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/keychain_darwin.go) 的实际规则：

- 统一服务 `lark-cli`，系统 Keychain 项 `master.key` 保存主密钥；加密凭据文件写到 `~/Library/Application Support/lark-cli/`，不读取 config-dir 覆盖。
- 逻辑 account：`appsecret:<appId>`、`<appId>:<userOpenId>`、`tat:v1:<sha256(appId)>`。文件名将 `:` 等替换为 `_` 后加 `.enc`。
- 如果该共享目录已有 `master.key.file`，优先用文件主密钥；Keychain 不可用时，存储可能自动创建此 fallback。不能描述为“所有 Secret 必然只在系统钥匙串中”。本阶段不执行 `config keychain downgrade`。
- 默认 DPoP preferred 的设备授权还可能写 `dpop:key:v1:<id>`、`dpop:software:unlock:v1`、临时探测凭据及共享目录 `keysigner/` 下的密钥文件/锁；具体 provider 取决于发行构建和本机，需真实授权后记录实际选择。见 [store.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/dpop/store.go) 与 [software_signer.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/dpop/software_signer.go)。
- 具体 DPoP 路径：共享目录 `keysigner/key_store.lock`；L1 Secure Enclave 在系统钥匙串中使用 tag `keysigner` 和动态 label；L2 使用 `keysigner/signer.keychain`、`keysigner/keychain.pass`、`keysigner/keys/<sha256(label)>.json`；L3 使用 `keysigner/software-file/<sha256(label)>.json` 和 `unlock.lock`。元数据/解锁secret/探测项通过统一凭据服务产生对应 `.enc` 文件。见 [native Keychain signer](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keysigner/signer_keychain_darwin.go) 与 [Enclave signer](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keysigner/signer_enclave_darwin.go)。
- config-dir 内可写 `logs/auth-YYYY-MM-DD.log`（响应路径、状态、logID、截断命令等）、`locks/refresh_<appId>_<openId>.lock`、`cache/auth_login_scopes/<sanitized_device_code>.json`（requested scopes）。不提交这些记录，尽管官方日志不写完整 token，也不能当作公开证据。
- 同应用/同用户可能读写既有共享凭据，独立 configInstance 只隔离 Vesivo SQLite 状态，不可承诺 token 隔离。专用新 app 是避免干扰现有 app 凭据的最小办法。

上述源码边界已结合本次真实实例核对：项目配置/发现数据权限为 0600，共享凭据目录为 0700，配置是 keychain 引用，共享目录有加密凭据文件，原生主密钥元数据可见。新 CLI 进程能恢复同一账号。DPoP 的实际状态为 available、provider `macos-keychain`、L2；未观察到 `master.key.file`。这是当前实例的实际足迹，不是全局无其他写入、完全项目隔离或真实换账号试验的证明，详见 `evidence/phase1/real-read.json`。

## refresh、注销与事件

`auth status` 的 `identities.user.refreshExpiresAt` 只在已存 refresh token 时填充，适配层映射 `refreshTokenPresent`，不读取或输出 token 本身。访问 token 接近/已经过期时，CLI 可使用有效 refresh token 在下一次 user API 调用时自动刷新；需真实验证之后才能说明本账号的可持续时长。

[no_refresh_token.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/no_refresh_token.go) 明确：仅 `offline_access` 不够，应用必须启用 **Refresh user_access_token** 并发布过包含此设置的版本；租户审批/撤权仍可能阻断。不能承诺永久静默续期。

[logout.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/logout.go) 会尝试对当前 app 中所有用户的 refresh/access token 发服务端 revoke、删除本地凭据并清空用户记录。**不作为测试清理**，适配器不提供 logout。

[events/im/register.go](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/events/im/register.go) 的 `im.message.receive_v1`、read/recalled 等事件仍是 `AuthTypes:[bot]`。本人消息增量采用轮询，不使用 `event consume --as user`。

## 消息时间、分页、线程和结果核对

- [官方历史 API](https://open.feishu.cn/document/server-docs/im-v1/message/list.md) 明确请求 start/end 为 Unix **秒**，消息 create/update 为 **毫秒**；排序在分页过程中不可更改。适配器逐页保留 page_token/has_more。
- 官方文档未明确承诺时间端点的包含/排除关系。不能仅由文档推断；轮询请求严格不早于批准的秒级下界，后续重叠窗口也夹到该下界，本地毫秒裁剪并按 message_id 去重。离线覆盖严格开区间替身；真实端点行为仍需实际观察。若要纳入边界上的全部消息，需要本人明确批准更早的请求下界，不能静默外扩读取。
- 只读取已选择会话的有限时间段。chat 容器在普通群只返回话题根消息；本阶段不扩展 thread 容器、不展开 thread replies，不承诺覆盖话题内部增量。
- 此轮询按创建时间补读；存储按 ID 保留首次可见 snapshot，同 ID 的后续编辑/删除不会覆盖既有记录。首次 snapshot 可含当时的 update_time/deleted 字段，但不实现旧消息编辑、撤回的变更追踪，也不承诺恢复所有消息缺口。
- [发送](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/skills/lark-im/references/lark-im-messages-send.md)与[回复](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/skills/lark-im/references/lark-im-messages-reply.md)的 uuid 幂等键最长 50 字符，同键一小时内去重；不是永久 exactly-once 保证。
- 收到消息 ID 仅表示平台成功响应；再以 getMessage 回查 chat_id、sender.id/type、正文和普通回复 parentId 才标 verified。rootId/threadId 被保留，但目前不参与话题位置验收。不据此推断对方收到或已读。
- 结果未知时优先核对已有 message_id 或后续轮询发现的候选，候选正文相同并不能证明是同一逻辑操作；没有确凿平台关联信息时保持 unknown，不无条件重发。
- 已知发送记录 message_id 的回流可标代理自身消息；同 sender 本人的其他消息只能是 self_unattributed，为后续人工接管提供候选信号。

## 历史验证快照（最终结果见交接）

本人绑定、当前配置/凭据足迹和会话发现已获真实只读证据。p2p 实际 6 页/268 个（228 用户、40 机器人），group 实际 9 页/404 个（401 普通群、3 话题群），两类均耗尽 API 分页；这不等于完整覆盖全部客户端 UI 会话，也不代表轮询过这些会话。

本次已取得并保存 refresh token；初始 `real-read.json` 是身份/发现阶段的历史快照，后续 `message-read.json` 记录自然 access 过期恢复：`needs_refresh → ready`，同 app/user、真实 user API 成功、持久化到期时间前移，没有再次登录。没有捕获 token 端点原始响应，不承诺永久静默续期。实际授予四项消息读取/会话权限与自动追加的 `offline_access`；唯一请求但未授予的权限是 `im:message.send_as_user`。

本人已另选定一条用户私聊和一个普通群，最近三天历史真实通过：104 与 35 条，全部基线不待回复。正文只解码 text，其余 post/image 仅元数据，系统事件保留无发送者状态且永不回复。累计六窗口、19 次消息列表请求（含失败/诊断），连续三轮块为两会话 / 10 秒等待 / 27,057 ms / 6 次请求，干净新进程续读成功。没有新增消息或延迟样本，也没有真实限流，因此新消息验收与完整测量仍 pending，限流等故障仍是模拟证据。

11-21四条旧目标发送提案已dry-run但本人未批准发送，当时也暂缓scope。11-23已允许申请scope，补授后仍缺该项、等待审批；实际消息发送仍未批准。没有真实普通发送/回复或自身发送回流验证。不会把既有 OAuth、平台权限、发现结果、历史读取或 dry-run 当作对外发送许可。接入详细步骤与客户端引导材料见 `onboarding-materials.md`。

配置阶段曾在服务端返回创建结果后被默认执行沙箱阻止共享目录落盘。本版本没有注册结果恢复缓存；已根据原授权使用扩权执行、stdin 交接现有 Secret，恢复同一应用，未再次创建、重置凭据或降级存储。失败和恢复均保留在 `evidence/phase1/oauth-storage-failure.json`。后续 CLI 管理应在发起远程注册前确认实际存储权限，失败时不能盲目重复 `--new`。
