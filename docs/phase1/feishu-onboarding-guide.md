# 飞书本人账号接入：研发与管理员操作指南

> 第一阶段接入验收已通过：28/28必要项、90/90工程用例、最终独立审查与严格gate均通过。本人批准的4条已单次verified，6次get及新两窗已结束，无unknown/重发。许可现已关闭，后续不得重放；真实/模拟与测量限制见 [最终交接](final-handoff.md)。显式develop合并记录以Git历史和会话交接为准，不进入第二阶段。

本文用于复现第一阶段的技术接入，并为后续普通用户图形化连接引导提供依据。它不是最终用户安装说明，不实现第二阶段客户端，也不构成新的账号、应用、权限或消息操作授权。

**当前操作边界：本批4条消息及验证读取经本人精确批准并已执行结束；不追加发送或读取。** 五项消息scope具备且同绑定，四条真实平台ID/本人/目标/正文/回复关系均已回查，真实与模拟边界见最终交接。下文开发命令只作复现说明，不能重放本批许可。

2026-11-23新目标的六个获准读取窗口已用尽并停止，当前不追加消息读取。“保持只读”不表示可以继续轮询；后续涉及真实账号的示例须在本人新通知与对应具体授权下使用，不能复用本轮已结束的读取额度。

## 1. 产品身份与底层技术配置

Vesivo 的既定体验是：连接本人账号，发现本人既有私聊和群聊，由本人选择会话，之后按本人管理的授权在原会话以本人身份处理消息。App ID/Secret 是官方 CLI 的 OAuth/API 技术上下文，不是用户的聊天对象；配置了技术应用不意味着改为“与应用机器人对话”。请求必须明确 `--as user`，失败不自动切换 bot。

锁定版本的 `auth login` 先读取配置，再用配置的 App ID/Secret 发起 device OAuth；没有发现标准二进制内置公共客户端、完全没有 App ID 上下文的直接登录路径。[登录实现][login]、[device flow][device-flow]。本人身份与机器人身份有独立权限，发送 shortcut 明确支持 user，私聊发现也明确要求 user。[发送身份定义][send-source]、[会话发现实现][chat-list]

**普通用户最终不应手工安装 CLI、操作终端、准备开发环境或自行创建维护飞书应用。** 由 Vesivo 管理 CLI 并提供图形化配置授权是已确定的交付目标。本指南中的管理员配置和 Secret 交接是开发验证路径，不能原样成为最终连接流程。

尚需后续验证的分发问题包括：官方 CLI 及其技术应用配置是否适合嵌入分发、跨租户/普通用户如何获得所需用户权限、应用发布与组织审批要求、升级后的兼容与凭据归属。第一阶段证明当前真实账号的接入情况，不能据此承诺“打包 CLI 即可跨租户免配置、免审批”。需要确认的工程前提不改变本人账号代理产品形态。

## 2. 版本、资产与本地前置条件

以 [`config/cli-lock.json`](../../config/cli-lock.json) 为唯一版本记录；本指南固定：

|项目|固定值|
|---|---|
|官方仓库|`larksuite/cli`|
|发行版本/tag|`1.0.100` / `v1.0.100`|
|源码 revision|`ac22a60a23d66c37d43a7ec6d9e99b99a4320356`|
|验证资产|`lark-cli-1.0.100-darwin-arm64.tar.gz`|
|资产 SHA-256|`d068a27f608335016a8a7fb1b3cd1fccfb96bda92075a027e2bf1c4c23134e30`|
|解压后二进制 SHA-256|`eb2c76160059bd76ed91946a9d2e7f93f6b6d455df0c7b084bb9d8abf6fb1c78`|

来源：[官方固定发行][release]。开发期仅将该资产放入项目 `.local/cli/`，按 [`runbook.md`](runbook.md) 校验两个摘要，不运行 `latest`、npm postinstall、全局 CLI/skills 安装或系统配置变更。第一阶段宿主的运行成功不等于 macOS 15、新设备、安装包或分发验收。

以下示例使用已有 Node 24+ 和项目内二进制。所有 `/ABSOLUTE/...`、`<...>` 都必须替换为经过确认的占位值；不应原样执行：

```sh
VESIVO_WORKTREE='/ABSOLUTE/PATH/TO/VESIVO_PHASE1_WORKTREE'
VESIVO_CLI="$VESIVO_WORKTREE/.local/cli/lark-cli"
VESIVO_CONFIG="$VESIVO_WORKTREE/.local/lark-config"

# 仅本地验证，不登录、不授权、不读取会话。
node tools/phase1.mjs init-private
node tools/phase1.mjs verify
```

上面两个 Node 命令需在该 worktree 根目录运行。`init-private` 不覆盖既有配置，也不创建操作许可。已有会话配置不能因“重新开始”被清除。

## 3. 配置目录、系统凭据与执行权限

每次 CLI 调用明确传入项目配置目录：

```sh
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" auth status --json
```

这一命令仍会读取已授权的凭据存储；有真实配置时，只有在本人已允许相关检查后才能运行。设置目录环境变量只决定配置路径，不赋予操作系统权限，也不隔离所有凭据。[目录实现][workspace]

命令示例默认子进程没有继承其他 CLI 的 app/token/profile 或第三方代理 workspace 变量。正式引导应使用现有适配器的受限子进程环境，排除这些覆盖来源；不能只设置 config dir 就信任当前账号，也不应打印环境变量的真实值。不要为此永久修改用户 shell、PATH 或全局环境。

|位置|作用与隔离边界|
|---|---|
|项目 `.local/lark-config/config.json`|应用与本人记录；Secret 使用 keychain reference，通常为 0600|
|同目录 `logs/`、`locks/`、`cache/auth_login_scopes/`|认证元数据日志、账号刷新锁、no-wait 请求 scope 记录；不提交|
|项目 `.local/state/` 与私有映射/许可文件|SQLite、游标、消息、脱敏对应关系和本地操作范围；不提交|
|系统 Keychain：`service=lark-cli`、`account=master.key`|官方 CLI 共享加密主密钥，不按项目 config dir 命名|
|`~/Library/Application Support/lark-cli/`|加密凭据与原子写入临时文件：如 `appsecret_<appId>.enc`、`<appId>_<userOpenId>.enc`、`tat_v1_<sha256(appId)>.enc`|
|同一共享目录的 `keysigner/`|DPoP 密钥、元数据与锁；实际布局取决于 provider|

[凭据键规则][keychain]、[macOS 存储实现][keychain-macos]、[认证日志][auth-log]。同 app/同 user 在另一个项目里可能使用同一份凭据；独立 `configInstance` 只能分隔 Vesivo 状态，不能宣称 token 完全隔离。

DPoP 的准确潜在写入范围为：

- `keysigner/key_store.lock`，以及统一服务下的 `dpop:key:v1:<id>`、`dpop:probe:v1:<id>` 等加密记录。
- L1 `macos-secure-enclave`：系统钥匙串中 tag `keysigner`、动态 label 的原生密钥。
- L2 `macos-keychain`：`keysigner/signer.keychain`、`keysigner/keychain.pass`、`keysigner/keys/<sha256(label)>.json`。
- L3 `software-file`：`keysigner/software-file/<sha256(label)>.json`、`unlock.lock`，以及 `dpop:software:unlock:v1` 对应加密记录。

见 [DPoP 存储][dpop-store]、[原生 Keychain signer][native-signer]、[Secure Enclave signer][enclave-signer]。这些是源码允许的路径，不代表本次全部产生。当前实例实际观测为 DPoP `macos-keychain/L2`、key available，未观察到 `master.key.file`；不宣称获得 Secure Enclave L1 保护。

官方存储实现优先尝试已有文件主密钥，也可能在 Keychain 不可访问时创建 `master.key.file`。因此不能无条件声称 Secret 全部仅在系统钥匙串里。本阶段不主动触发降级，不执行 `config keychain downgrade`，不把 `HOME`/`CODEX_HOME` 指向项目来绕过隔离或系统权限。

**先确认实际执行权限，再发起远程注册。** 在受限执行环境中，即使本人已批准项目外凭据写入，普通子进程沙箱仍可能阻止它；需使用环境提供、经审核允许的实际外部写入权限。不要把沙箱错误误诊为 Secret 错误或飞书拒绝，也不要通过改存储策略绕过。

## 4. 准备或复用技术配置

### 4.1 首次使用官方 CLI 创建技术配置

仅在本人明确批准官方技术配置创建、系统凭据写入和所需平台动作后，用新的项目专用配置目录执行：

```sh
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  config init --new --brand feishu --name vesivo-phase1
```

`--new` 不是普通登录：CLI 调官方注册接口，服务端模板固定为 `PersonalAgent`；请求包括 `auth_method=client_secret` 和 `request_user_info=open_id tenant_brand`。CLI 显示官方 URL/二维码并等待用户在官方页面完成操作。[注册请求][registration]、[创建流程][init-flow]

`--name vesivo-phase1` **只设置本地 profile 名称**，不能指定飞书服务端应用显示名、scope、机器人能力或模板内容。v1.0.100 没有 `config init --new --scope ...` 或 `--app-name ...` 参数，不应发明。服务端模板的实际名称、权限和组织要求必须在官方页面或对应配置中核对。[init flags 与保存逻辑][init-source]

这一 CLI 本地创建路径不调用消息发送或 skills 安装。保存 App Secret/config 后还会取得一个临时 TAT，向 `/open-apis/application/v6/larksuite_cli_app/probe` 发凭据探测请求；该路径不持久化 StoredTAT，且不构成本人消息发送。[probe 实现][probe]。根入口可能刷新版本提示缓存，不会自动更新锁定二进制。

### 4.2 已有合法配置优先核对，不反复初始化

如果本项目已经存在正确 app、本人和租户记录，先做经批准的状态与身份核对，不要再运行 init。相同项目中的重复 init 或相同 profile 名称更新可能覆盖配置；App ID 改变时还可能清理旧凭据。`--name` 不能替代对目标目录及既有 profile 的检查。[配置保存逻辑][init-source]

`config bind` 只支持复用 OpenClaw/Hermes/Lark Channel 已有的技术应用凭据，不是无应用上下文登录；它可能改变绑定和身份策略，不是本阶段的便利性修复命令。[bind 实现][bind-source]

官方二进制还支持 `LARKSUITE_CLI_APP_ID` 与 `LARKSUITE_CLI_USER_ACCESS_TOKEN` 的环境凭据模式，可不提供 Secret，但仍要求已有合法签发的 UAT 和 App ID；不提供这份 token 的交互签发或自动续期，且会禁用 auth/config 交互管理。当前 Vesivo 适配层没有将其作为已验收路径，不要索取 token 来替代正常授权。[环境 provider][env-provider]

### 4.3 注册成功而本地保存失败：恢复同一配置

本次曾发生：官方页面已完成注册、CLI 已报告 AppCreated，但默认执行沙箱阻止创建共享凭据目录，CLI 退出 5，返回 `internal/sdk_error`，项目 config 尚未保存。

正确恢复顺序：

1. 停止，不再 `--new`；从受控私有输出核对已创建的 App ID。
2. 使用本人批准的实际写入执行权限解决同一目标目录的访问问题。
3. 在官方平台确认同一个配置，取得其现有 Secret；不重置、不撤销、不另建。
4. 只通过 stdin 将 Secret 交给 CLI，完成已有配置保存和后续验证。

下面示例中的私有文件仅是一次临时交接方式，须由本人认可、限制为 0600，并在成功核对后删除；Secret 不得出现在 argv、聊天、命令回显、Git 或公开日志：

```sh
# 仅在本人已批准恢复同一个 app、私有输入文件已准备好后执行。
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  config init --app-id '<EXISTING_APP_ID>' --app-secret-stdin \
  --brand feishu --name vesivo-phase1 \
  < "$VESIVO_WORKTREE/.local/<OWNER_APPROVED_PRIVATE_SECRET_FILE>"
```

这里没有 `--new`。成功后核对 App ID 一致、配置已保存且 Secret 是 keychain reference，再删除这一明确的临时明文交接文件；不能声称因此清理了机器上所有可能的凭据副本。

v1.0.100 的注册 `device_code` 和结果只在创建进程内存中，没有可恢复的注册缓存或 resume 命令。展示 URL 的 `user_code` 不能代替 `device_code`。保存失败时进程退出，不能依赖正常 auth 日志找回 Secret：正常响应日志只有路径、状态、log ID 等；通用错误日志仍需当作私有数据。[注册实现][registration]、[Secret 存储][secret-storage]、[认证日志][auth-log]

失败前还可能已经访问或创建系统主密钥，不能从“config 不存在”推断没有任何外部写入。恢复经过和限制记录在 [`oauth-storage-failure.json`](../../evidence/phase1/oauth-storage-failure.json)；本次已恢复同一应用，未重复创建、重置、注销或降级，临时明文文件已删除。

## 5. 四层权限与最小 scope

应用权限、应用发布、组织审批和本人 OAuth 是不同门槛；完成一个不代表其余全部完成。

|层次|管理员/用户需要核对的内容|不能据此推断|
|---|---|---|
|应用权限启用|与 CLI 当前 App ID 对应的技术配置是否具备所需用户身份权限；只选本阶段确需项|启用了就等于当前本人 token 已授予|
|配置发布/生效|平台要求发布新版本时，变更是否进入已生效版本；部分安全设置也要求发布|保存草稿即已生效|
|租户/组织审批|权限和用户可用范围是否受管理员审核、测试范围或租户策略限制|个人确认可绕过组织审批|
|本人 OAuth|本次 token 实际 `granted`、`missing`；是否匹配本人账号和正确技术配置|页面点击完成意味着请求 scope 全部获批|

在平台页面按功能名称核对权限和审批状态，不固定假定某个页面布局或按钮顺序长期不变。不点击无关权限的“全部开通”，不因使用 CLI 就忽略应用/组织门槛，也不为便利验证修改已有业务应用。

研发/管理员可按以下顺序核对，最终页面名称和生效规则以实际官方平台为准：

1. 先用 App ID 定位正确的技术配置，核对所属组织与负责人，避免同名配置误操作。
2. 在权限管理中逐项搜索下表的读取 scope，确认选择的是用户身份能力；已经启用的项不重复申请，不扩大到其他业务域。
3. 若页面提供免审开通，只处理已批准的读取项；若显示待审核或被组织禁止，保留原状态及诊断，等待必要管理员处理。
4. 平台要求发布才能生效时，核对发布范围、权限变更和已生效版本；保存草稿后不要直接假设用户可授权。
5. 续期需要时另核对安全设置中的 Refresh user_access_token 及包含该设置的已发布版本；不要通过关闭 DPoP 简化流程。
6. 最后再发起所需本人 OAuth，核对实际 granted/missing；已持久化的部分授权结果可继续诊断，不能由管理员后台勾选代替本人授权。

当前im:message.send_as_user的审批和新本人补授已完成，两层scope已核对；上述流程不能申请其他业务权限或自动发送消息。

|本阶段能力|最小相关 scope|本次证据与当前操作状态|
|---|---|---|
|稳定本人身份 `user_info`|不另申请手机号、邮箱、员工 ID 或通讯录字段权限|已真实核对本人、app 与租户|
|本人既有私聊/群聊列表|`im:chat:read`|已授予并分页验证；发现不等于获准读消息|
|消息读取基础|`im:message`；官方历史 API 的纯只读基础也可用 `im:message:readonly`|本次实际获授前者；后者是后续最小化设计依据，未经需要不改当前授权|
|本人私聊历史与消息回查|`im:message.p2p_msg:get_as_user`|已授予，读取仅限本人选定会话和时间范围|
|本人群聊历史与消息回查|`im:message.group_msg:get_as_user`|已授予，同上|
|本人原会话发送/回复|`im:message.send_as_user`，并有相应消息基础权限|审批后scope已fresh核对；本批4条另获精确批准并已执行，额外发送仍未获准|
|续期请求|CLI device flow 自动追加 `offline_access`|已实际获授且收到 refresh token；仍不是无限续期保证|

不申请 bot 发送、联系人目录、反应、附件、文档、任务、日历权限。即使某 scope 的平台名称含“发送”，也不能扩大本次只读操作授权；实际发送仍需要发送 scope 和精确本人动作许可两道门槛。

源码依据：[用户读取/发送权限定义][history-source]、[发送定义][send-source]、[自动附加 offline_access][device-flow]；原始历史字段说明参见[官方历史 API][history-api]。公开 OpenAPI 会话列表说明与锁定 CLI 的 p2p 扩展可能有差异，p2p 行为以锁定版本参考、源码与实际证据共同判断。

## 6. 本人 OAuth：启动、完成与部分成功

只在技术配置已正确保存、本人已批准登录及凭据续写后执行。以下示例专门只请求读取相关权限，不包含当前推迟的 send-as-user，不使用可能拓展到其他域的 `--recommend`、`--domain all` 或无参数登录：

```sh
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  auth login \
  --scope 'im:chat:read im:message im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user' \
  --no-wait --json
```

CLI 会自动加 `offline_access`。`--no-wait` 的 stdout 是**裸对象**，不是普通 API 的 `ok/data`：

```json
{
  "verification_url": "<EXACT_OFFICIAL_VERIFICATION_URL>",
  "device_code": "<PRIVATE_DEVICE_CODE>",
  "expires_in": 600,
  "hint": "<CLI_GUIDANCE>"
}
```

`expires_in` 以实际值为准，600 仅示例。校验并向本人展示官方 URL/二维码；URL 作为不透明字符串保留，不擅自改写或追加参数。`device_code` 留在受控短期状态中，不提交或公开；它不是 App Secret，也不是 user_code。设备码仅用于这一授权事务，不能当长期配置复用。

本人完成官方页面后，恢复同一流程；不要为了检查结果短超时反复重开 login：

```sh
# 仅在本人完成对应授权后，使用该事务的私有 code。
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  auth login --device-code '<PRIVATE_DEVICE_CODE>' --json
```

设备码会进入该必要 CLI 子进程的 argv；引导层不能把它写入操作日志、通用进程调试或复制命令历史。最终客户端应从受控授权事务生成参数，而不是要求普通用户粘贴代码。

完成输出同样是裸 `authorization_complete`：

```json
{
  "event": "authorization_complete",
  "user_open_id": "<PRIVATE_OPEN_ID>",
  "user_name": "<PRIVATE_DISPLAY_NAME>",
  "scope": "<SPACE_SEPARATED_GRANTED_SCOPES>",
  "requested": ["<REQUESTED_SCOPE>"],
  "newly_granted": [],
  "already_granted": [],
  "granted": ["<GRANTED_SCOPE>"],
  "missing": [],
  "refresh_token_issued": true,
  "expires_at": "<ACCESS_TOKEN_EXPIRY>"
}
```

字段是契约形状示意，不能用于判断本次实际结果。若权限未齐，还会有 `warning.type=missing_scope`；即使 exit code 是 **3**，本人 OAuth、token 和账号记录也可能已经成功持久化。源码顺序是先保存 key/token、同步用户记录，再检查缺失权限；JSON 路径通过 `ErrBare(ExitAuth)` 退出，不一定另有标准 stderr 错误信封。[登录完成顺序][login]、[结果输出][login-result]、[退出码][exit-codes]

本次实际情况正是：本人 OAuth 成功，四项消息读取/会话 scope 加 `offline_access` 已授，唯一缺项是 `im:message.send_as_user`；不能把 exit 3 整体解释成“未登录”。这是11-21的历史结果；11-23已明确补授该项，仍返回missing。等待审批，不反复要求本人重登。

图形引导至少应分开记录 `authorizationStarted`、`loginCompleted`、`grantedScopes`、`missingScopes`、`readCapabilitiesReady` 和发送能力状态。授权完成与所有业务能力可用不是同一个布尔值。普通 API 仍严格按 `ok/data` 解析，不能为 auth 特例放宽所有命令的成功判断。

## 7. Refresh、到期和身份核对

仅申请 `offline_access` 不保证实际取得 refresh token。锁定版本明确指出：对应技术配置需要启用 **Refresh user_access_token**，并发布过包含该设置的版本；组织策略仍可能限制。管理员核对的是对应配置的安全设置和已生效版本，不是通过删除 token 或 logout 来测试。[无 refresh 的原因与修复说明][no-refresh]

`refresh_token_issued=true` 表示登录返回的 token 确有 refresh token；`auth status` 的 `identities.user.refreshExpiresAt` 也只在存储记录有 refresh token 时填充。既不输出 token 值，也不以 `offline_access` 字样替代这两项证据。[登录结果][login-result]、[身份诊断][identity-diag]

|本地状态|锁定版本语义|安全处理|
|---|---|---|
|`ready` / `available=true`|本地 token/key 可用|仍需本人 API 成功证明平台当前接受该身份|
|`needs_refresh` / `available=true`|access 接近到期或已过期，但 refresh 仍在有效期内|下一次 user API 可触发正常续期；不应提前拦截为“请重登”|
|`missing` 且 refresh 失效/不存在|不能靠本地自动续期恢复|停止依赖操作，具体诊断后才进入必要的重新授权|
|`missing` 且 DPoP key unavailable/inconsistent|即使 refresh 到期时间尚未来到，key/绑定也不可用|先恢复已批准的安全存储访问，不跳过 key 检查、不降级|
|`error` / `verify_failed`|存储、进程、网络或平台验证失败|保留具体类型，不能统称“登录失效”或盲目重复授权|

[TokenStatus][token-store] 与 [UAT 续期流程][uat-client]。本地 status 默认不联网；`--verify` 会验证多种身份，不能不加区分地用它增加 bot 请求。第一阶段使用明确 `--as user` 的 `user_info` 交叉核对，随后再读取一次 fresh status，以免使用续期前的到期元数据：

```sh
# 以下均仅在本人允许身份核对及正常凭据刷新时执行；不读取聊天正文。
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" auth status --json
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  api GET /open-apis/authen/v1/user_info --as user --format json
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" auth status --json
```

原始 user_info 可能含个人资料，以上仅用于受控研发诊断，不应直接输出到共享日志或聊天。常规验收入口用 `node tools/phase1.mjs identify`，仅保留所需稳定 ID 和脱敏摘要。绑定必须同时包含 tenantId、appId、userOpenId、configInstance；切换其中任何一项都不能复用旧选择、游标或操作许可。

status 是裸 camelCase 对象：`appId`、`identities.user` 等；DPoP 安全字段包括顶层 `tokenType`、`dpopKeyStatus`、`dpopKeyProvider`、`dpopKeySecurityLevel`。[status 实现][status-source]。这些安全诊断字段来自实际存储与可加载的 key，不是仅靠 `dpopMode=preferred` 推断。当前 normalized `authStatus()` 只返回约定的安全子集；本次 provider/L2 证据来自筛选后的 CLI 原始状态，不能说适配层已经输出所有诊断字段。

本次最新 [`message-read.json`](../../evidence/phase1/message-read.json) 记录：自然 access 过期后 `needs_refresh → ready`，同 app/user、成功 user API、持久化到期元数据前移，未重新登录。这支持“本次正常续期恢复已观察”，没有捕获或提交原始 token 响应，也不承诺长期或永久静默续期。较早 [`real-read.json`](../../evidence/phase1/real-read.json) 中“尚未实测续期”是当时快照，应结合后续证据阅读。

## 8. 登录后的会话选择与只读门槛

权限齐全仍不能默认读取全部会话历史。先在本人已批准发现列表的情况下运行 `node tools/phase1.mjs discover`；私有结果供本人选择，公开只记录脱敏别名和分页完整性。

会话必须按稳定 ID 绑定，并保留真实 `chatMode`。私聊还需明确 `p2pTargetType=user` 和稳定的目标 ID；未知模式、机器人私聊、缺少目标元数据和话题群不进入本阶段选定范围。显示名、预览示例或列表中可见均不构成读取许可。

本次本人明确选定两个会话，并批准最近三天有限历史与短时增量观察；已验证历史和进程重启续读。新消息观察期间没有新增消息，因此真实新消息发现与延迟仍未验收；不能把空轮询通过当成新增消息验收。普通群返回的系统事件可能没有发送人，已按 `msgType=system` 保存且永不进入待回复队列。

消息正文与真实标识保留在不跟踪私有存储，未发往模型、聊天或 Git；附件未默认下载。本次没有进行消息发送、回复、创建任务或日程。精确读取范围、累计窗口、请求计数、系统事件修复和证据限制见 [`message-read.json`](../../evidence/phase1/message-read.json)，不要把此指南当作继续轮询的无限授权。

## 9. 常见错误与恢复判断

|现象|判断依据|最小处理|
|---|---|---|
|官方页面完成、AppCreated 后 exit 5，`internal/sdk_error`/mkdir denied|远程创建已完成，本地 Secret/config 可能未保存|恢复同一配置及实际存储权限；stdin 输入现有 Secret；不重复 `--new`|
|裸 `authorization_complete` + exit 3 + missing scope|账号可能已持久化，只是部分能力缺权|检查 event/granted/missing 和 fresh identity；当前发送缺权等待审批，不重登清理|
|`config/not_configured`|当前目录/profile 无有效技术配置，或指向错误位置|核对实际 config dir、profile 和既有记录，不自动创建替代配置|
|`authentication` / token invalid、expired|可能是真失效，也可能可续期；不能只看 access 到期|区分 needs_refresh、refresh 有效性、DPoP 和网络；由正常 user API 续期|
|`authorization/missing_scope`|本人 token 未授所需权限|核对本人 granted；只有对应动作仍被批准时才处理必要补授|
|`authorization/app_scope_not_applied` 或平台待审核提示|应用开通、已发布版本或组织审批缺口|管理员核对同一配置与审批状态；用户重登本身不能补齐应用权限|
|Keychain locked、DPoP key missing、共享目录不可写|OS 存储/执行环境问题，不等于飞书账号错误|按原授权恢复实际存储访问；不重设 HOME、不改成 bot、不降级存储|
|登录完成但没有 refresh token|仅 offline_access 不足，可能缺安全设置/发布|核对 Refresh user_access_token 与生效版本；不承诺永久连接|
|`api/rate_limit` 或 network 错误|请求被限流或网络失败；与 scope 不是同类错误|有界退避/重试读取，窗口失败不前移游标；不为验收制造高频真实请求|
|成功或错误信封与预期不同|命令可能是 auth 特例、schema 缺项或版本漂移|先按锁定版本契约判断并核对哈希，不把任意 JSON 都当成功|

`auth logout` 会尝试服务端 revoke，并清理当前 app 的本地用户记录，不能作为无副作用的测试清理。[logout 实现][logout-source]。移除项目目录也不等于移除了共享凭据；任何此类清理均需单独明确授权。

## 10. 本次事实、源码结论与后续引导建议

|类别|可以准确说明的内容|
|---|---|
|本次真实已验证|同一技术配置恢复；本人 OAuth、稳定绑定与跨进程恢复；实际共享存储足迹和 DPoP L2；私聊/群聊分页发现；选定会话有限历史及续读；自然 access 过期后的续期恢复|
|本次真实未完成|新增消息到达/发现延迟；原会话本人发送和回复；真实写入结果未知恢复及自身发送回流。发送和 send-as-user 启用当前明确推迟|
|本地模拟或 dry-run|故障、幂等、未知结果、自身回流等夹具；固定 CLI 请求预览。不是对真实租户或真实接收人的验收|
|锁定源码结论|内部 OAuth 配置要求、裸 auth 输出与 exit3、凭据隔离边界、refresh 判断、logout 副作用；不自动扩大到未来版本|
|后续设计建议|将授权事务、权限分层、实际存储许可、可诊断错误和会话选择设计为图形引导；不要求普通用户终端/建应用；跨租户分发方案仍需验证|

第二阶段可据本次经验设计以下可审阅步骤：检测本地 CLI 版本与存储能力；识别或建立正确的技术配置；说明实际本机写入；呈现官方本人授权页面；区分“已连接”和各能力缺权；确认稳定账号绑定；只展示可选会话并等待本人选择。每一步都应能继续已有进度，而不是失败后从头注册或让用户重登。

本指南不新增引导实现、模型调用、自动回复或发送批准。第一阶段必要真实验收未全部通过时保持未完成，不合并 develop；最新状态以 [`acceptance.json`](../../evidence/phase1/acceptance.json) 和对应时间的证据为准。

## 固定版本依据索引

以下源码链接全部固定在 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`，便于后续升级逐项比较；OpenAPI 文档为平台说明，不能代替本次真实证据。

[release]: https://github.com/larksuite/cli/releases/tag/v1.0.100
[login]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go
[device-flow]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/device_flow.go
[send-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/shortcuts/im/im_messages_send.go
[chat-list]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/shortcuts/im/im_chat_list.go
[workspace]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/core/workspace.go
[keychain]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/keychain.go
[keychain-macos]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/keychain_darwin.go
[auth-log]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keychain/auth_log.go
[dpop-store]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/dpop/store.go
[native-signer]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keysigner/signer_keychain_darwin.go
[enclave-signer]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/keysigner/signer_enclave_darwin.go
[registration]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/app_registration.go
[init-flow]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/config/init_interactive.go
[init-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/config/init.go
[probe]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/config/init_probe.go
[secret-storage]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/core/secret_resolve.go
[bind-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/config/bind.go
[env-provider]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/extension/credential/env/env.go
[history-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/shortcuts/im/im_chat_messages_list.go
[history-api]: https://open.feishu.cn/document/server-docs/im-v1/message/list.md
[login-result]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login_result.go
[exit-codes]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/output/exitcode.go
[no-refresh]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/no_refresh_token.go
[identity-diag]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/identitydiag/diagnostics.go
[token-store]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/token_store.go
[uat-client]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/uat_client.go
[status-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/status.go
[logout-source]: https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/logout.go
