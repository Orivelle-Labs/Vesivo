# 2026-11-23：同一飞书技术配置的权限申请跟进

> 最终跟进：审批后应用与本人scope已核对生效；本人另行精确批准7c46210a方案，4条消息已单次发送并verified，新两窗口已结束。本文旧缺权/待审过程保留历史含义，最终数据与限制见 [最终交接](final-handoff.md)。

本文记录本轮权限申请过程，供研发、管理员与后续图形化引导使用。本人 OAuth 事务已完成，CLI 退出 3，`authorization_complete` 的 `missing` 仍含目标 scope；本人反馈“等待审批”。能力继续 pending，尚未获准。不要把申请过程、页面展示或本文命令示例当成已获权限或可发送消息的证明。

本轮只申请唯一缺项 `im:message.send_as_user`，复用原技术配置和本人绑定，不新建应用、不扩大到其他业务权限，**不发送任何消息**。原会话本人身份交互的产品方案不变。

## 1. 与 2026-11-21 延期的关系

2026-11-21 本人明确要求保持只读，并将发送及发送权限开通推迟。该历史范围下，接入指南和检查点记录了不发起相关申请的边界。

2026-11-23 本人调整测试目标，并明确允许开始申请缺少的权限。这一新指示允许恢复当前唯一缺项的权限申请与相应本人 OAuth，**没有同时批准原会话发送或回复**；无需再询问是否允许开始申请。页面要求本人确认、平台要求管理员审批时，仍必须完成对应主体的实际操作，不能由本地记录代替。

新目标的元数据已匹配并用稳定 ID 绑定；此前会话的读取预算和发送提案不自动迁移。本人随后批准新目标最近三天、最多六窗口、至少10秒间隔、每会话每窗口200条上限的有限只读验证。历史与全部六窗口观察已结束；没有发送。具体数量与内容类型见新消息证据，不把系统记录等同于普通聊天正文。旧消息状态保留，旧发送方案归档为不可执行状态。

公开证据使用脱敏别名，不记录联系人名称、群名称、真实 App ID、chat ID、peer ID、设备码或 token：

- [`target-change-20261123.json`](../../evidence/phase1/target-change-20261123.json)：新选择的元数据、发现来源和许可边界。
- [`permission-application-20261123.json`](../../evidence/phase1/permission-application-20261123.json)：同一绑定、应用 scope、UAT 与申请进度。

这两个文件会由主 agent 随真实结果更新；本次记录不能覆盖或抹去原验收快照，也不能将旧会话验收当成新会话验收。

## 2. 本轮已核对的分层状态

|层次|当前实际观察|结论边界|
|---|---|---|
|本人、租户、技术配置|同一 binding 已核对，当前 user 状态 ready|已有连接可用，不需要重新 `config init --new`|
|应用已启用的用户身份权限|`auth scopes --json` 成功；用户范围 count 为 5，目标 scope 未出现|应用查询当时没有报告目标 scope 已启用|
|当前本人 UAT|原读取权限、`auth:user.id:read` 与 `offline_access` 可见，目标 scope 未出现|本人当前 token 尚不具备目标 scope；本轮没有请求无关的身份权限|
|官方 scope-apply 页面|已在同一配置的官方地址完成登录，页面显示“当前无需开通任何权限”，没有提交表单|没有可证的申请提交或审核批准；页面文案不能覆盖 CLI 查询结果|
|显式单 scope 本人 OAuth|同一事务 complete 已返回 authorization_complete、exit 3、missing_scope；原读取 scope 保留|本人报告等待审批，目标 scope 未授予；不重复发起同一待审请求|
|消息操作|发送许可仍未给出，本轮写入消息数为 0|获得平台 scope 后也不能直接发送测试消息|

公开证据已分别记录：scope-apply 页没有可提交表单；本人在 OAuth 页面反馈等待审批；complete 实际仍缺目标 scope。没有捕获平台审核回执，因此不声称具体审核主体、队列或审批期限。

应用 scope 查询、本人 UAT 授权、门户页面状态、组织审核和 Vesivo 本地动作许可是不同事实。即使同一时刻出现不一致，也不能无证据归因为缓存、权限已开通、组织拒绝或申请已提交。

## 3. 官方申请入口与 CLI 能力

锁定官方 CLI 仍为 v1.0.100，revision `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`。实际执行前核对 [`cli-lock.json`](../../config/cli-lock.json)，不运行 latest，不更改远程或安装全局软件。

源码 `internal/errclass/classify.go` 的 `ConsoleURL` 生成官方申请页，并使用 query escaping 预选指定 scope。以下只有占位符，**不含实际 App ID**：

```text
https://open.feishu.cn/page/scope-apply?clientID=<URL_ENCODED_CURRENT_APP_ID>&scopes=im%3Amessage.send_as_user
```

[固定 ConsoleURL 实现](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/errclass/classify.go#L563)；同文件 `permissionRecoveryHint` 明确区分：`app_scope_not_applied` 走开发者/应用权限申请，`missing_scope` 的 user 身份走本人 OAuth。

URL 带指定 scope，只能证明请求页面时携带了这个参数；不证明页面实际出现申请项、已点击提交或审批完成。本次页面没有表单，因此没有提交收据。不要为制造一个“提交成功”记录而试调猜测的接口、切换其他应用或新增无关权限。

v1.0.100 的 auth/config 命令中没有代为批准应用 scope 的命令。`auth scopes --json` 是只读查询；通用审批能力和其他应用访问范围设置不能当作飞书 API scope 的管理员审核接口。没有管理员审核权限时，保留 pending 与具体需要的主体，不声称本地调用可以绕过平台。

## 4. 应用权限与本人 token 的查询契约

以下示例只说明准确参数；真实账号操作始终由主 agent 串行执行，使用同一配置及已批准的本机凭据写入权限。不要修改 HOME、CODEX_HOME、PATH 或已有业务配置：

```sh
VESIVO_CLI='/ABSOLUTE/PATH/TO/PINNED/lark-cli'
VESIVO_CONFIG='/ABSOLUTE/PATH/TO/CURRENT/PRIVATE/lark-config'

LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" auth scopes --json
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" auth status --json
```

|命令|实际查询对象|机器输出与注意事项|
|---|---|---|
|`auth scopes --json`|当前技术配置已启用的 scope；底层使用 TAT 读取同一 App ID 的应用信息|裸 `{appId,brand,count,userScopes,tokenType:"user"}`，旧响应可能是 `scopes`；不是本人 token 的 granted|
|`auth status --json`|本地本人授权、token/key 可用性、scope 和到期元数据|裸 camelCase 对象，以 `identities.user.scope/status/available` 为准；ready 不代表所有业务 scope 齐全|

来源：[auth scopes](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/scopes.go)、[应用信息查询与 user scope 过滤](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/auth.go#L145)、[auth status](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/status.go)。TAT 只用于此次应用元信息查询，不把本人消息交互改成 bot。

如果应用信息查询因缺少元信息权限失败，不为方便诊断追加申请 `self_manage` 等无关权限；可在已授权的同一应用官方页面核对，保留具体失败原因。当前本轮应用查询已经成功，无需为此新增权限。

状态和权限结果只做必要字段筛选后归档；真实 App ID、用户资料、凭据和原始响应留在受控私有记录。既有 UAT 中观察到额外 scope，不代表本轮申请过它；报告应分别列出请求集合与实际观察集合。

## 5. 显式申请唯一缺失的本人 scope

主 agent 已按本人新授权完成下面的精确 no-wait + complete 流程；示例用于复现参数，不要求现在重复申请：

```sh
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  auth login --scope 'im:message.send_as_user' --no-wait --json
```

不带 `--recommend`、`--domain im`、`--domain all`，也不使用无参数登录。锁定源码将该 scope 从 domain/recommend 的批量集合排除，因为部分租户即使个人代理也需要管理员审核；显式 `--scope` 才保留本次准确申请。scope-only 路径不拉取全域权限目录。[登录范围与批量排除](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go#L181)、[排除表](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login.go#L683)

CLI 会自动附加用于续期的 `offline_access`，所以“本次唯一新增的业务权限”为 send-as-user，不是承诺 wire request 只有一个字符串。没有发起会话读写、附件、日历、任务或其他业务授权。[device flow](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/device_flow.go#L79)

no-wait 返回裸 `{verification_url,device_code,expires_in,hint}`，不是 `ok/data`。官方 URL 原样呈现，设备码只属于本次私有授权事务；等待本人完成后，由主 agent 使用同一个有效 code 继续，不要求本人操作终端，不为了观察进度反复重开流程：

```sh
# 仅在本人确认完成当前官方授权页后执行。
LARKSUITE_CLI_CONFIG_DIR="$VESIVO_CONFIG" "$VESIVO_CLI" \
  auth login --device-code '<PRIVATE_CODE_FROM_THIS_FLOW>' --json
```

不在文档、聊天、公开日志或 Git 中保存真实设备码。合法补授会更新 token/key 与账号状态，不是对飞书会话发送消息；仍需使用先前已批准的实际本机凭据访问权限，不能按沙箱错误提示降级存储。

## 6. 页面、审批与 OAuth 结果的判定

`auth login` 请求本人授权，不是一个绕过应用开通/租户审核的批准命令。如果技术配置未开通、组织要求审批或该权限不可申请，可能在启动阶段拒绝，也可能完成部分授权并返回缺项。不能以“已经出现 OAuth 页面”推断应用权限一定就绪。

|真实返回/页面|应该记录的状态|后续动作边界|
|---|---|---|
|scope-apply 显示无需开通，无表单|`no_actionable_form`，申请未提交、未批准|继续核对 CLI 应用/UAT 与显式本人授权结果，不制造提交记录|
|页面有申请项并已实际提交|submitted，并保存明确的申请回执/时间|只有平台明确待审才写 awaiting_review；不等于 approved|
|平台要求本人确认|awaiting_owner_confirmation|只在对应页面完成相应本人动作，不能自行把 pending 改为 granted|
|平台明确要求管理员审核|awaiting_admin_review|交由有权限的管理员处理；不以 CLI 重试代替审批|
|平台明确禁止或不开放|denied/unavailable，并保留具体原因|停止相同申请的盲目重试，不改本人身份产品方案|
|完成输出含 `authorization_complete`，但 missing 仍含目标 scope|login completed、目标 capability pending/denied，按实际原因细分|账号可能已持久化；不盲目重登、不 logout 清理|
|完成输出与 fresh status 均含目标 scope|user scope granted，再核对同一 binding 和原有必要读取能力|仍不执行发送；另有精确消息操作许可门槛|

完成输出是裸 `authorization_complete`，包含 requested/granted/missing、refresh_token_issued 等；部分成功可能退出 **3**。锁定代码先保存 token/用户记录，再校验缺失 scope，不能把 exit 3 整体误认为未登录。平台 `status_message` 可保留待审核、禁止申请等诊断，应按实际内容记录，不能预先替平台决定。[完成输出与部分成功](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/cmd/auth/login_result.go#L248)、[scope 与平台状态提取](https://github.com/larksuite/cli/blob/ac22a60a23d66c37d43a7ec6d9e99b99a4320356/internal/auth/device_flow.go#L430)

如果审批完成后平台要求重新授权，应在该实际条件成立后重走所需 scope 的本人流程；不要自动重复同一待审请求。对补授后的 token 必须检查实际 granted，不能假定旧读取权限和刷新能力均被完整保留。

## 7. 已补录结果与后续条件

已补录结果为：complete exit 3、authorization_complete、原读取 scope 保持、send-as-user 仍 missing；本人报告等待审批。后续只在本人通知审批变化或平台条件已变化时核对，不自动重复同一申请。证据需要持续区分：

1. scope-apply 登录后的准确页面状态、无可提交表单，以及申请是否真实提交/获批。
2. 本次 no-wait 请求范围、对应本人确认和 complete 的真实 exit/event；不提交 URL 中的真实配置标识或 device_code。
3. granted/missing 和平台诊断；若仍缺权，区分应用开通、用户授予、组织审批或平台能力限制。
4. fresh 本人状态、同 app/user/tenant/config binding、原有必要读取 scope、refresh 元数据与可用 DPoP key；不记录 token。
5. 权限申请与消息操作分开记账：新目标历史与六窗口观察已完成，结果见 [本轮状态](current-status-20261123.md)；消息写入仍为0。

不要把仅打开页面的行为归类为真实消息写入，不把申请获准当成消息发送获准，也不把 scope granted 当成必要发送/回复验收已经完成。第一阶段完成门槛、develop 合并条件和第二阶段边界保持原要求。

本次只新增此跟进说明；完整版本锁定、首次技术配置、凭据隔离、存储失败恢复、自然续期与普通用户引导设计依据继续见 [`feishu-onboarding-guide.md`](feishu-onboarding-guide.md)。该指南中较早的延期描述是原快照，当前申请授权变化以本文件和 2026-11-23 新证据为准，发送仍待明确许可。
