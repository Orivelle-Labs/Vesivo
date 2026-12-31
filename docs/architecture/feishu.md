# 飞书接入与权限

青雀以本人身份在已有私聊、普通群和话题群中工作。一次操作要同时符合应用可申请的权限、本人实际授予的权限和青雀内的会话许可。[首次连接](../phase4/user/guide.md#第一次连接飞书)只解决账号和平台接入，收信与代理执行各自启用。

桌面客户端使用随包的官方 CLI。[Web 授权与长连接试验](#web-授权与长连接试验)仅覆盖本机模拟的只读流程。

## 账号和凭据

首次连接和续授权默认申请[会话、消息及表情读取权限](../../crates/vesivo-core/src/feishu.rs)。同一应用续授权会保留已授予的工具范围，新应用从基础权限开始。以下权限均需结合当前账号和会话许可核对。

| 操作 | 飞书权限和本机限制 |
| --- | --- |
| 收信 | 需要 `im:chat:read`、`im:message` 和对应的私聊或群聊读取权限。仅缺少表情读取权限时仍可收信。 |
| @我专项收信 | 在群消息读取权限之外，单独授权 [`search:message`](https://github.com/larksuite/cli/blob/main/shortcuts/im/im_messages_search.go)。首次连接不申请。关闭专项或缺少搜索权限时，常规收信与本机搜索仍可用。 |
| 判断已有回应 | 需要 `im:message.reactions:read`。飞书明确拒绝该权限后，[连接服务](../../crates/vesivo-core/src/feishu/connection.rs)会为当前账号保留缺权状态，直至重新授权。刷新本机登录信息不能恢复这一权限。 |
| 发送文字 | 需单独授权 `im:message.send_as_user`。自动发送还要求能核对本人是否已用表情回应。见[发送确认与派发](agent.md#发送确认与派发)。 |
| [添加表情](https://open.feishu.cn/document/uAjLw4CM/ukTMukTMukTM/reference/im-v1/message-reaction/create) | 除表情读取权限外，需已有的 `im:message` 或 `im:message.reactions:write_only`。青雀只在本人逐条确认后添加，不提供删除操作。见[表情回应](agent.md#表情回应)。 |

[连接服务](../../crates/vesivo-core/src/feishu/connection.rs)通过[锁定版本的官方 CLI](../../config/cli-lock.json)管理应用配置和本人登录。[首次配置](../../crates/vesivo-core/src/feishu/preparation.rs)与账号授权分步进行。受控窗口使用非持久会话，限制导航和外部跳转。组织审批尚未完成时，已建立的登录可以保留，缺少的权限仍不可用。

macOS 飞书组件在 Vesivo 自有目录内保存文件主密钥、加密凭据和软件 DPoP 材料。[登记恢复凭据](../../src-tauri/src/model.rs)另存系统钥匙串。目录权限为 `0700`，秘密文件为 `0600`。凭据与宿主 CLI、普通浏览器和[模型凭据](models-and-credentials.md#凭据和配置变更)分开。取消引导、归档未完成的准备、断开本机连接和撤销服务端授权的效果见[恢复飞书连接](../phase4/user/guide.md#恢复飞书连接)。

[登录保护](../../crates/vesivo-core/src/feishu/protection.rs)区分新授权与已有登录。本人发起首次授权、重新授权或扩权时，默认使用官方 CLI 的 `preferred`，优先申请 DPoP。飞书只签发 Bearer 时，工作进程核验本次回执和本人身份后自动使用。两类凭据共用身份、权限、会话和操作审批检查。旧调用方显式传入 `requireDpop: true` 时，本次授权仍要求 DPoP。

已绑定设备的登录在日常使用和续期时保持 `required`。本人再次授权时，工作进程在换取凭据前核对原应用和策略，记录本次切换，再将 CLI 临时设为 `preferred`。成功读回 DPoP 后恢复 `required`。只有通过[新授权核验](../../crates/vesivo-core/src/feishu/tests/preferred.rs)的 Bearer 才能替换原绑定。启动、普通重连和续期都不能把缓存里的 Bearer 当作新授权。

[扩展权限](../../crates/vesivo-core/src/feishu/extension.rs)根据当前有效授权判断可用能力。界面锁定已授权项，工作进程也会在创建登录会话前拦截重复申请。组合能力需要满足全部权限。曾被接口明确拒绝的表情或搜索权限，不能靠刷新旧登录恢复。

申请新权限期间，工作进程暂停使用原连接并锁定原账号和应用。取消、过期、授权被拒或网络中断时，若尚未收到成功回执，工作进程会先撤销本次临时策略变更，再核对原登录。核验覆盖独立配置、应用、登录保护、本人身份、租户和配置实例，按实际读回的权限恢复。若应用或保护策略异常，或本人身份无法确认，连接保持停用。CLI 已报告新登录成功时，必须核对该次回执。恢复不重放授权码、不打开授权页，也不重新创建应用。主动断开会终止恢复。见[扩权回归测试](../../crates/vesivo-core/src/feishu/tests/extension.rs)。

### 登录核验与应用切换

CLI 报告授权成功后，工作进程核对本机配置、应用和账号，再核对本人身份。仅在 `preferred` 下接受本机明确报告的 Bearer，新登录还要匹配授权回执的到期时间和续期凭据状态。如果首次读取的同一应用 Bearer 记录不匹配，最多再读一次本机状态，不重放授权码。旧版未验证的 Bearer 需要本人重新授权。续期时凭据类型发生变化、DPoP 密钥不可用、签名失败或保护信息冲突都会中止使用。

旧版换取凭据时若出现 `bearer_issued`，且仍保留同一应用、账号和已核验的 DPoP 登录记录，可由本人点击「恢复原连接」发起核验。无法直接恢复时，可沿用原应用重新授权。

已绑定设备的连接在无法直接恢复时可能显示[重新选择应用](../../crates/vesivo-core/src/feishu/replacement.rs)。本人点击后，工作进程生成独立目录和准备编号，沿用飞书官方选择页面。选回原应用时不写入配置或发起登录。新应用的配置、凭据和设备密钥单独保存。中断后只能由本人继续本次选择或返回原应用。两个不同的应用都返回 Bearer 时，停止推荐创建应用，可重试原应用或在「设置 → 诊断日志」查看详情。

切换前仍以原账号为本机绑定，未通过核验的连接无法执行收信或代理操作。本人确认时再次核对应用、凭据类型和保护状态、租户和账号，在同一事务内停用旧许可、暂停处理并切换当前配置和账号。新配置实例拥有独立的消息库和许可范围，原记录不迁移，模型配置不变。返回原应用不会在飞书端删除应用或撤销授权。

[本机诊断](../../crates/vesivo-core/src/diagnostics.rs)按授权会话记录步骤，授权成功后读回失败记为 `dpop_readback`。本机编号独立生成，应用短码取自独立环境标识和应用 ID 的摘要。每个换取凭据的进程使用[独立日志目录](../../crates/vesivo-worker/src/adapter/login_log.rs)，只提取本次响应中可核对的 `x-tt-logid`，否则留空。登录前记录与已核验账号分开。导出时按当前可见范围重建[单条摘要](../phase4/user/guide.md#组件与诊断)，不含完整应用 ID、原始命令、响应正文或凭据。

## Windows 专用账户

Windows 工程版使用[官方 CLI 原包](../../config/windows-assets.json)。Windows 版 CLI 会使用当前账户的注册表和系统密钥提供程序，单独更改文件目录不能隔开这些凭据。Vesivo 为指定桌面用户注册一个按需启动的[虚拟服务账户](https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/understand-service-accounts)，安装和修复需要管理员权限，日常运行使用普通账户。Windows 管理账户密码。服务名由构建渠道和桌面账户 SID 一起派生。开发版和候选版使用不同的服务账户、密钥和数据目录。

- 工作进程确认服务的可执行文件、运行账户和进程编号。[本机命名管道](../../crates/vesivo-worker/src/windows/security.rs)限制连接者，服务检查来访工作进程的映像和存活状态。工作进程退出后，服务自行停止。禁止把服务路径、CLI 命令或任意文件路径作为网页参数。
- [服务](../../crates/vesivo-worker/src/windows/server.rs)使用系统公共应用数据目录下的 `Vesivo\<服务名>\profile`，文件由服务账户和系统访问。服务启动 CLI 前校验随包二进制。官方 CLI 配置、登记恢复材料和设备码留在服务侧，桌面协调器以临时编号继续授权。主窗口和飞书授权窗口使用不同的 WebView2 目录。授权页使用 InPrivate，关闭网页消息、宿主对象和自动填充。
- [密钥保护](../../crates/vesivo-core/src/feishu/protection.rs)在 Windows 上识别平台密钥提供程序 L1、软件密钥提供程序 L2 和软件文件 L3。新授权使用 Bearer 后仍保留原有 DPoP 密钥级别要求，后续再次取得 DPoP 时不能改用更低级别的密钥。
- 服务不可用时保留本地数据和诊断入口，禁止改用当前用户的飞书 CLI。清除配置或全部数据之前会先检查服务并确认飞书侧清理；服务不可用时保留本地配置和授权，仍可单独清除消息正文。已发出的写请求若无法确认结果，必须先核对原请求。清理中断时，[凭据记录](../../crates/vesivo-worker/src/adapter/service_profile/ledger.rs)仅允许继续清理已确认归属的条目。

这套设计隔开宿主 CLI 和 Vesivo 的飞书登录，依赖受保护的安装目录和 Windows 账户权限。它不提供 AppContainer 级的文件和网络限制，也无法防范管理员或已控制桌面会话的软件。模型凭据由[桌面用户单独保存](models-and-credentials.md#凭据和配置变更)。

## 目录和未读消息

[会话列表](../../client/conversations.ts)区分目录同步、消息读取和需要本人处理的事项。

- 按账号建立目录基线。私聊和群聊[按活跃顺序一起请求](https://github.com/larksuite/cli/blob/v1.0.100/shortcuts/im/im_chat_list.go)，每页最多 50 个。首页顺序只在当前登录期间保留，加载历史页不能覆盖该顺序。
- 主动[查找群聊](../../client/composables/useGroupSearch.ts)单独按活跃顺序请求群目录，每页最多 30 个群。每次点击最多翻查 5 页，出现新匹配即停。关键词留在本机。该目录独立分页，不替换混合首页或把历史群标为新发现。目录同步不直接读取群消息，新纳入的群沿用已有设置。
- [临时置顶](../../crates/vesivo-core/src/inbox/chats.rs)在当前账号的群目录记录中保存截止时间。工作进程只向已核验的本人界面提供有效期限，前端按本机时间移出到期项。置顶不修改读取许可、未读数或代理策略。群内待办保留原审阅目标，与置顶行合并显示。
- 「待处理」按会话列出未完成事项，同一会话仅显示一次。下方的「其他未读与新会话」显示尚未打开的新发现会话和本机未读数大于零的会话。历史翻页、重复同步、基线和本人消息不会产生新来信。有消息的会话按最近发言时间倒序，其余会话参考飞书首页顺序。尚无会话动态时，最多预览 10 个最近活跃的会话。
- [未读记录](../../crates/vesivo-core/src/inbox/unread.rs)按账号、会话和消息 ID 保存在本机。升级时按入库顺序还原旧版计数对应的来信，数量或时间无法核对时保留本机提醒。没有未读数的旧消息仍可搜索。每批新增的对方消息更新动态标识，包括迟到和时间相同的来信。
- 持续收信时，收到来信和刷新近期目录时通过[飞书已读查询](https://github.com/larksuite/cli/blob/v1.0.100/skills/lark-im/references/lark-im-message-read-status.md)核对本人已读状态。仅查询当前授权时间内、跟随全局读取且未暂停的可见会话。新来信每批最多 50 条，目录刷新时轮查一批剩余消息。只扣除本次请求中明确已读且仍有提醒的消息。缺失、无效或查询失败的消息保留提醒。单独限次读取不增加后台查询。
- 用户主动打开会话且最新一页加载可见后，`chats.markRead` 只清零匹配账号、会话和动态标识的未读数。新发现的空会话也可在打开后清零。没有待办的已读会话从未读列表移除，当前阅读位置、消息和待确认回复保留。青雀不向飞书写入已读状态。
- [群免打扰查询](https://github.com/larksuite/cli/blob/v1.0.100/shortcuts/im/mute_filter.go)每批最多 100 个群聊。优先查询本页，混合首页有余量时轮查缓存中的其他群。按群 ID 更新普通消息免打扰状态，查不到时沿用上次结果，从未确认过的群保持可见。免打扰群从「其他未读与新会话」和最近活跃中隐藏，可主动搜索和临时置顶，均不显示未读角标。显式添加的免打扰群可在[重点关注](agent.md#重点关注)中查看。免打扰不改变读取、处理或发送权限，@本人或 @所有人的待办回复仍进入「待处理」。
- 待审阅草稿、待补充决定等事项在「待处理」中展示。回复范围只决定哪些来信触发起草，收信范围独立维护。

## 持续收信

[收信授权](../../crates/vesivo-core/src/inbox/grants.rs)按账号保存许可。全局读取使用明确的 `global` 范围，覆盖未排除且没有单独读取设置的个人私聊与群聊，包括两种话题群。单独许可到期或撤销后保持停用。编辑有效许可、排除再解除都保留用量。旧限时许可须显式转换为持续收信，沿用原起点和游标。

[后台工作进程](../../crates/vesivo-core/src/inbox/monitor.rs)在窗口隐藏时仍能收信，无需模型。运行中的收信调度约每 30 秒尝试刷新近期目录。每轮选一个符合条件的会话，活跃会话优先，每三轮留一轮按顺序检查其他会话。新开的持续收信没有到期日或累计次数上限，同一会话两次读取至少间隔 30 秒，每个窗口最多 100 条消息、4 次读取请求。网络错误、限流、休眠和排队都会影响延迟。

持续收信达到单轮上限时，如果还有下一页，工作进程会[暂存已核验的分页](../../crates/vesivo-core/src/inbox/poll/pagination.rs)，下次轮到该会话时按原时间范围续读。读完最后一页后才写入消息、推进游标并更新未读数。补收时优先核对近期来信的已读状态，其余随目录刷新轮查。暂存内容只在内存中保留，合计最多 32 MiB，超过时缩短查询时间范围重新读取。暂停、撤权、退出或分页失败会丢弃相应的暂存内容，恢复后从上次提交的游标和当前许可范围重新读取。限次许可仍要求在单个窗口内读完。

新授权以授权时间为边界，按毫秒过滤较早内容。新发现的会话沿用该起点。分页前重查账号、排除状态、许可和期限，重叠页按消息 ID 去重。游标和事件身份持久化，避免重启后重复建任务。未知来源的本人消息会触发保守暂停。

### 话题收信

[飞书群模式](https://open.feishu.cn/document/uAjLw4CM/ukTMukTMukTM/group/faq?lang=zh-CN)包括话题群（`chat_mode=topic`）和开启话题模式的普通群（`chat_mode=group`、`group_message_type=thread`）。目录未提供普通群消息模式时，遇到话题活动且窗口仍有额度才查[群详情](https://open.feishu.cn/document/uAjLw4CM/ukTMukTMukTM/reference/im-v1/chat/get)，只保留消息模式并缓存查询时间。普通群里单独开启的话题也按消息的 `thread_id` 隔离。已知必须使用话题的群缺少有效标识时，停止相应的起草和发送。

[群历史](https://open.feishu.cn/document/uAjLw4CM/ukTMukTMukTM/reference/im-v1/message/list)只提供话题根消息。[话题读取](../../crates/vesivo-core/src/inbox/poll/threads.rs)按 `container_id_type=thread` 从新到旧分页，在本机核对会话、话题、授权起点、保留期和本轮截止时间。每个话题分别记住上次完成的范围，重叠两秒去重，与群内其他读取共用请求和消息额度。持续收信轮查最近七天在本机出现过的话题。授权前未见过根消息且没有本机记录的话题无法仅靠群增量发现。话题首页明确返回不可见（`230073`）时，五分钟后再试，不推进该话题游标。

### 旧话题中新发的直接提及

[`reading.mentions`](../../crates/vesivo-core/src/inbox/mention_settings.rs) 只保存当前账号的选择，默认关闭。启用且已授权时，[专项收信](../../crates/vesivo-core/src/inbox/poll/mentions.rs) 在常规收信之外检查已发现、允许继承持续收信的群。排除、暂停、单独许可和无权读取的会话不在请求内。每轮结束约一分钟后再查，未完成时按五秒间隔继续，每个分片最多四次请求。

工作进程用本人身份、最多十个群、固定时间段和 `is_at_me` 查询，每页最多 50 条。起点不早于专项开启、持续收信授权及最近七天，已完成区间回看十分钟以容纳索引延迟。检查期间冻结查询条件，分页令牌和待核实的 ID 只保存在内存中。仅在整轮完成后更新专项进度，常规收信游标独立。索引延迟过长或新群发现过晚时仍可能漏收。

适配器只返回搜索命中的消息 ID。收信端重新读取消息，核对账号、群、话题、时间及明确提及本人的 ID，丢弃本人消息、已删除消息和仅提及全员的命中。可读取的同话题直接引用按原有规则补齐。通过校验的消息按原 ID 去重，复用已有的活动、待处理和回复流程。原帖过期也可凭新回复重新发现话题。

搜索结果不包含本人后续的发言。符合自动发送范围的专项来信先保留，等常规收信覆盖首次收取时刻后再判断。话题消息还要求该话题成功读完。重复命中、未完成的分页和话题不可见都不能解除等待。已开启逐条确认时，仍可直接起草交给本人审阅。

### 本群话题与全文搜索

[`data.topics` 和 `data.messages`](../../crates/vesivo-core/src/inbox/data/topics.rs) 共享[可见消息范围](../../crates/vesivo-core/src/inbox/data/visible.sql)。每次先核对当前账号、群权限、读取起点和七天保留期，再按话题聚合、筛选、分页和定位命中。搜索文本只用于本次本机查询，不另建正文副本。草稿定位和搜索定位都限定在当前群和话题，切换话题不会改写发送目标。

[话题标题与预览](../../crates/vesivo-core/src/topic/text.rs)在读取时从可见消息中提取。仅用可读原帖生成标题，优先取独立标题行。预览和搜索先去掉已识别的成对样式标记，再截取正文或匹配片段。消息存储和发送依据保持原样。

## 会话正文

有待判断的来信时，工作进程用本人身份[批量查询消息表情](https://github.com/larksuite/cli/blob/v1.0.100/internal/registry/catalog/services/im.json#L4150-L4353)。每批最多 20 条消息，每条每页最多 10 个表情，按消息各自的令牌最多读 4 页。持续收信将其作为状态查询，有限读取许可逐页消耗当前窗口的剩余额度。[适配器](../../crates/vesivo-worker/src/adapter/parse.rs)只提取本人添加的表情类型和时间。分页不完整、计数冲突或权限不明时，保留人工核对，不根据统计数推断本人操作。

普通回复通过 `parent_id` 查找直接引用的消息。[话题内的回复](https://open.feishu.cn/document/server-docs/im-v1/message/intro)中，`parent_id` 和 `root_id` 可能都指向根消息。原文必须与回复属于同一账号、会话和话题，跨页也能显示。收信先完成全部分页，再用窗口内剩余的请求和消息额度按需补读缺失的直接引用。同一目标每轮只查一次，不递归读取。接口不能预先按时间过滤单条消息，返回后核对身份、会话、消息 ID、授权起点、本地保留期和先后顺序，不合格的结果直接丢弃。

[补读原文](../../crates/vesivo-core/src/inbox/quotes.rs)保存在独立的 `message_quotes` 表，只保留展示文字、提及和必要的身份、时间信息。它不进入普通消息列表、未读统计或新任务，不赋予附件、云文档或发送权限。正常分页收到原消息后，正式记录取代缓存。撤回或手动删除正文后只保留去重所需的信息，后到的分页和新回复不能恢复原文。旧消息缺少引用时，可用已有的 `reading.run` 提交本机这条回复的 ID，由后端从已保存的引用关系确定唯一目标。

[消息适配器](../../crates/vesivo-worker/src/adapter/parse.rs)保留普通文本原文，将富文本和卡片中的可读内容单独保存为 `richText`。展示时按提及键匹配姓名，旧消息在编号和标识一一对应时可以使用本机联系人名称。群聊按本人的标识、平台的全员提及记录和可见的富文本全员提及节点判断回复资格。文本中只有 `@_all` 占位符或 `<at user_id="all"></at>` 标记时也进入待处理，发送需逐条确认。全员提及和直接提及同时出现时只计一次。卡片按钮仅展示文字。消息列表和发送前复核使用相同的原始卡片格式。启用自动阅读后，附有飞书云文档的来信卡片可提供可见文字和链接。删除本机正文会一并清除卡片、富文本、文档链接和提及姓名映射。

旧消息缺少正文或提及信息时，可主动调用带 `restoreMessageId` 的 `reading.run` 补读单条消息。该操作使用现有会话读取窗口，仍受授权起点、暂停状态、间隔和次数限制。读取前检查本机记录，写入前核对账号、会话、消息、时间、发送者、类型及已有文本。补读只更新展示字段，保留收信游标、未读数和处理记录，已撤回或已删除正文的记录不可补读。

消息图片仍受 24 MiB 和单边 32768 像素限制。系统解码上限为 6400 万像素，超出的非隔行静态 PNG 可在 1.28 亿像素内[逐行缩小](../../crates/vesivo-worker/src/adapter/images/large_png.rs)。工作进程按面积采样，将透明区域合成到白底，生成长边 2048 像素的预览，再走原有 JPEG 编码与模型输入校验。文档图像不走此路径。读取失败时，内部诊断只记录错误分类，原图、图片标识、解码器输出均不写入诊断。

## 资料、消息和日历

[策略编辑器](../../client/components/PolicyDialog.vue)收集授权范围，[平台工具](../../crates/vesivo-core/src/feishu/tools.rs)在执行前重新校验参数、身份和许可。

| 能力 | 执行条件 |
| --- | --- |
| 来信文档 | [自动阅读](agent.md#来信云文档)由当前账号、模型、会话授权和本轮来信共同限定。按需申请云文档、知识库、表格、文件和演示文稿的读取权限。文件下载、插图与幻灯片截图独立核对。 |
| 固定资料 | 每份策略最多 10 份指定资料，其中知识库链接最多 1 个。解析节点、读取 docx 正文和对外分享分别授权。改动链接后重新勾选可分享资料。 |
| 回复 | 群内自动起草检查 @本人或 @所有人。本人也可从[关注事项](agent.md#重点关注)为原消息发起起草，发送必须逐条确认。详见[派发检查](agent.md#发送确认与派发)。 |
| 表情回应 | [逐条确认与回读](../../crates/vesivo-core/src/inbox/reaction_send.rs)核对本人、表情类型、原消息与现有回应。提交后比对平台返回的操作者和时间，再读取本人回应。回执不明时只核对原操作。 |
| 日程 | 限本人主日历。查空闲、创建事件和邀请指定用户分别判断，邀请状态与对方实际答复分开记录。 |

发送文字、添加表情、创建日程和邀请各有操作记录。结果不明时沿用原操作核对，见[执行与核验](agent.md#执行与核验)。

## Web 授权与长连接试验

[试验客户端](../../tools/feishu-web/read-only.mjs)只接受带端口的 `http://127.0.0.1`。应用、用户和密钥均为合成数据或临时生成。只请求目录、消息只读、本人私聊和本人群聊权限，不读取网页登录态、不持久化凭据与正文，不调用模型或发送消息。代码不进入桌面构建。

[模拟服务](../../test/phase4/web/feishu-web.test.mjs)通过 HTTP 和 WebSocket 验证[授权码流程](https://open.feishu.cn/document/authentication-management/access-token/obtain-oauth-code)、[PKCE 与令牌交换](https://open.feishu.cn/document/authentication-management/access-token/get-user-access-token)和断线补读。浏览器完成跳转后清除授权参数。回调校验一次性状态、地址、签名、租户、身份和权限。试验单独要求 [DPoP](https://www.rfc-editor.org/rfc/rfc9449.html)，拒绝过期、重复和仅返回 Bearer 的授权。

| 验证对象 | 本机结果与待核对事项 |
| --- | --- |
| 私聊与群目录 | [同一组样本](../../test/fixtures/feishu-web.json)的 10 个身份、目录、群免打扰、消息及已读请求与 [Rust 适配器](../../crates/vesivo-worker/src/adapter/parse/web_trial.rs)一致。缺少目标私聊即判覆盖不足。[群列表](https://open.feishu.cn/document/server-docs/group/chat/list)与 [CLI](https://github.com/larksuite/cli/blob/v1.0.100/shortcuts/im/im_chat_list.go) 的私聊范围仍需实测。 |
| [长连接](https://open.feishu.cn/document/ukTMukTMukTM/uYDNxYjL2QTM24iN0EjN/event-subscription-configure-/request-url-configuration-case)与补读 | 5 帧[群事件](https://open.feishu.cn/document/server-docs/im-v1/message/events/receive)中只有 1 帧触发提前读取，忽略重复、私聊、其他租户和未选群。按[本人历史消息](https://open.feishu.cn/document/server-docs/im-v1/message/list)游标补读，去重后得 3 条私聊和 2 条群消息，保留引用、提及和三种已读状态。循环分页或混入其他会话时不推进游标，停止、撤权或过期后拒绝迟到结果和排队读取。 |
| 线上适用范围 | 事件采用 SDK 解码后的模拟结构。未运行真实 CLI，未验证线上 SDK 鉴权、封包、心跳、重连或真实账号的令牌绑定、续期、撤销和密钥保管。[本人回复](https://open.feishu.cn/document/server-docs/im-v1/message/reply)另需授权、逐条确认和回执核验。 |

在[开发环境](../development/build-and-release.md#本地开发)中复现。第二条用已有 Chrome 跟随模拟授权跳转，可用 `VESIVO_UI_CHROME` 指定路径。

```sh
node --test test/phase4/web/feishu-web.test.mjs
VESIVO_WEB_BROWSER=1 node --test test/phase4/web/feishu-web.test.mjs
cargo test --locked --offline -p vesivo-worker web_trial
```
