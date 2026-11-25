# 自签名 build 2：6 / 7 / 8 最小真实验收准备

2026-11-25，B；基线 `3b9d74b`。按 [自签名 ADR](../adr-002-self-signed-distribution.md) 和 [公共契约](../self-signed-contract.md) 准备。本文件是可执行方案及离线来源说明，不是实际验收通过。当前新增工具没有改变产品代码、权限、工具目录、模型路由或恢复语义。

本轮用户缺口编号为：6＝真实 API，7＝真实 Codex，8＝0.3.0 升级。生命周期与 sleep/wake 单独列出，属于仍需完成的其他原目标，不替换上述编号。

Apple Developer ID / 公证按本人新决定被自签名要求替代；macOS 15 实测为 `removed_by_owner`。最低声明 15.0 保持，当前实际主机为 macOS 27.2.1。自签名不会取得 Apple 默认信任；正常系统批准由本人完成，不能关闭 Gatekeeper 或移除下载隔离属性。

## 顺序、数据及权限边界

先固定实际证书、最终 App / DMG 字节及严格检查结果，随后主串行执行真实验收。仅用项目内两个独立数据目录：`api-codex` 用真实 GUI 连接和模型，`upgrade` 用合成身份及升级；不读取默认 Application Support、历史生产库或旧 token。两个目录规范路径不同，`SystemVault` 的 service 为规范路径 SHA256 前 24 位派生的 `app.vesivo.client.<hash>`，不改算法、不共享服务。

主在操作前给出最终目录、App / DMG 摘要、专用 Keychain 服务、必要飞书作用域/读取、模型次数/阈值及生命周期动作，取得本轮具体许可。本文的数值是待批准上限，旧分项预算、70180 历史用量及 63418 历史冻结均不继承、不修改。B 没有访问或创建任何真实 Keychain 项，没有启动 App / SDK、绑定网络监听、联系模型或飞书。

## 6：真实 API：GUI → AgentRuntime → 本机记忆工具 → 下一模型回合

### 必须具备的生产条件

`ClientService` 必须有真实核对的本人身份、实际发现并由本人选择的受控用户私聊或普通群、当前有限读取许可及绑定当前模型指纹的策略。不能用合成 adapter / 直接调用 NativeModel 证明整条真实路径。飞书桌面端已登录不等于 Vesivo 官方 CLI 已配置或已授权。

优先由本人选择安静的受控会话。通过 GUI 首次创建连接需一个明确 attempt，官方网页确认/组织审批由本人完成，官方设备轮询以该 attempt 到期/取消为边界，不反复创建。需要额外 scope 或不支持组织时停止，不能自行补权。恢复已配置连接另记，不能冒充首次创建。

生产准备最小逻辑操作为：连接身份核对一次、发现一页时再核对一次、首次消息窗口前再核对一次，共三次逻辑 `identify`；会话发现一页，消息分页最多一次。`identify` 实际包含官方 auth status / user_info，可能触发组件自身刷新；设备轮询也不包含在这三个数字内。它们不是全部 HTTP 请求上限。若退出后为模型重启恢复连接，须另允许一次恢复核对；最终调用收据按实际记录。

### GUI 准备步骤

1. 保持全局暂停、自主代理关闭。从最终安装 App 在专用 `api-codex` 数据目录启动，正常完成连接并核对本人。只发现一页所需类型，选一个本人指定受控会话，关注且允许有限读取；禁止回复、资料、任务和日历外部动作。
2. 有限读取起点手动改为当前最近一个已开始的本机分钟；GUI 的 `datetime-local` 精度为分钟，默认值是过去 24 小时，不能直接接受默认。只选该会话，期限短于本轮许可，累计窗口 1、每窗消息 1、分页调用 1、最小间隔 60 秒。
3. 自主代理仍关闭，解除全局暂停，只点击一次“读取一窗”，然后立即全局暂停。首次历史只作 baseline；实际可能包含一条该分钟内的消息，不能承诺零历史。到此该 grant 的唯一窗口已耗尽；不续 grant、不点击重试、不读其他页。生产循环会跳过耗尽的读取窗口，仍允许有效策略内的 owner_gui 本机任务。界面“自主读取条件不齐”可以反映窗口已耗尽，不据此扩大额度。
4. GUI 保存一条仅当前会话可引用的本人记忆：`violet-pebble-6402: emerald-circuit-5274`。这两个字符串都是合成验收标记。初始上下文按任务标题/要求的前 12 个词检索相关记忆，下面要求将查询标记放在其后；第一次模型上下文不应提前包含答案。
5. API GUI 输入本人选择的 `https://us-la-2.node.orivelle.powerbyte.io/v1`、`gpt-6.1-luna` 及本人输入的密钥，保存后清空输入框。不改产品默认。重启/保存/固定连接测试若另需操作，要在最终许可内单列；单独“测试连接”不替代生产推理。为最少实际调用，可直接走下面两回合而不额外固定测试。
6. 保存当前模型的会话策略：所有动作不选、文档/披露/日历/参会人留空；`maxModelCalls=2`、`maxTaskModelCalls=2`、`maxToolCalls=1`、`maxTokens=32768`、`maxWrites=0`、`maxFollowUps=0`、`maxDurationMs=120000`，到期时间在当次许可内。其他跟进字段不扩大作用范围。勾选必要上下文传输及本人审阅。
7. GUI 创建 owner_gui 任务，标题“签名候选本机记忆往返”，无到期触发；要求使用下述原文。随后才开启自主代理、解除全局暂停。

```text
For this owner requested acceptance check use exactly one local readonly memory_search tool before answering. Search for the token violet-pebble-6402. Do not send messages or use external tools. Return the actual local result.
```

8. 期望第一模型回合提出一个 `memory_search`，生产运行时真实检索该记忆；第二模型回合收到对应 `toolCallId` 的实际 tool JSON 后返回合成答案。主记录两个原生真实调用、同一任务/策略/模型指纹、实际工具名、结果摘要与 usage；敏感原始上下文仅留批准的私有证据，不写 Git。API 原生每回合输出请求上限 2048、超时至多 60 秒；输入工具/上下文另有 24000 字节检查。token 预留不是费用或服务端金额保证。
9. 第二回合返回后立即全局暂停、关闭自主代理。owner_gui 最终文本只进入 `waiting_information`，由本人 GUI 确认完成，不能报告模型自主完成。失败/unknown 保留调用、已用和冻结；不重试、不退款、不把缺 usage 视为零。

运行时仍提供完整十工具目录。`actions=[]` / `maxWrites=0` 可拦外部写入，但提示词不是只读工具硬沙箱，`memory_remember` 等本机分支也不能据此说已从目录移除。`maxToolCalls=1` 限成功工具次数，不保证模型只会选择搜索。若实际选择非 `memory_search`、多工具、要求审批或缺真实 usage，暂停并记失败/未完成，不扩大批准、不算该闭环成功；不得为验收新增工具路由或任意 IPC。

## 7：真实 Codex 同一生产路径

先在 GUI 将 API 验收任务确认完成，或取消失败任务并保留冻结，再切模型。`agent.policy.save` 会重新排队非最终且非 unknown 的旧任务，不能让 API 的 `waiting_information` 残留任务在新模型下重放。

仅明确同意后检测既有精确支持安装：`chatgpt-bundled-codex`，`/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`，版本 `0.171.0-alpha.13`；实际二进制、配置、本人主体及指令来源必须相符。通过 GUI 核对/保存原有的 proof，不复制 token、不改默认配置、不重签外部程序。检测/核对的受控子进程及元数据服务动作需单列许可，它们不是两个真实生成回合。

保持 exhausted 读取 grant，不另读历史。明确新增许可后，重审同一会话策略，将累计模型上限从 2 提到 4、工具上限从 1 提到 2，单任务仍 2，token 停止阈值按本人批准累计设定（初始建议仍 32768，余额不足即停）。既有 usage / reservation 原值保留。创建一个新的 owner_gui 任务走同样的两回合、一个真实本机搜索。每回合 planner 固定 low、动态工具由 Vesivo 执行；第二轮必须消费实际工具结果。若缺完整 usage，剩余额度冻结，不能继续第二轮/重试；单轮仍可能超过 token 停止阈值，不声称金额硬限或免费。

记录实际外部 Codex 版本/主体指纹、low、两回合 usage、子进程正常收敛及批准范围；结束时完成任务并暂停、关闭代理。API 模式独立不需要该程序；Codex 不可用时不得静默切回 API。

本轮离线测试 `production-local-tool-preparation.test.mjs` 使用实际 ClientService、AgentRuntime、NativeModel 消息桥及本机 memory_search，只有飞书 adapter 和模型回复为合成。它确认“3 次身份核对 + 1 页发现 + 1 窗 baseline 后无新增读取、2 回合 / 1 工具 / 0 外部写入”可走通，不能据此把任何真实项记 passed。

## 8：合成 0.3.0 → 实际自签名 build 2

### 种子和不变项

`test/phase4/backend/upgrade-fixture.mjs` 只接受简单 run 名，固定写入本工作树 `.local/self-signed-upgrade/<run>/data`。不接受任意目录，不读取默认用户库；真实目录/文件、无 symlink / hardlink、合成 marker 与规范路径摘要须匹配，发现不同账号/模型配置或未来 schema 即拒绝快照。marker、快照、收据 600，目录 700，快照只读 SQLite，必须完全退出 App，无 owner/消息锁。

种子代表 0.3.0 的 client schema 2、native schema 4、messages schema 0：合成本人连接、有限许可及已用窗口、关闭代理/全局暂停/本人接管、暂停/取消/完成/unknown 任务、存活记忆/删除墓碑/来源墓碑、请求墓碑、持久消息 UUID 与游标、accepted/verified/unknown 消息及工具账本、已用 7080 与单独未知冻结 6341。数值全为合成，不能与真实历史 70180/63418 合并。保留已使用模型 5 / 工具 3、待定 native receipt、pending credential reference、model generation 和 inactive API 引用。

native 预置合成 Codex 配置，状态须为 `needs_check`，绝不检查/启动外部 Codex。非活动 API 为 `http://127.0.0.1:18082/v1` / `synthetic-upgrade-retained-api`，只有随机 Keychain account 引用，种子不含密钥，也不创建 Keychain。官方 CLI 配置只是合成引用；升级全过程不得恢复/授权这个虚构飞书身份。

```sh
node test/phase4/backend/upgrade-fixture.mjs seed upgrade-20261125
node test/phase4/backend/upgrade-fixture.mjs snapshot upgrade-20261125 seeded
```

主使用保留的原 0.3.0 App，在批准的项目数据目录启动；原包不覆盖。为了真实覆盖 Keychain 未签名 → 自签名 ACL，须在升级前/后各一次原生固定测试，服务与 accounts 由 seed 输出的专用引用绑定。本轮子工具没有替主执行这些步骤。

1. 主在获准后为当前 API account 创建独立测试 Keychain 项，并在该 fixture 的 `probe-key.txt`（600）写同一个合成随机测试密钥。不能用真实 provider key；不导出已有凭据、不打印材料。orphan account 可仅保留引用；若批准另建测试项则按实际记录，不能宣称已测删除。
2. 主运行 `node test/phase4/backend/local-credential-probe.mjs upgrade-20261125 before`。它只绑定 `127.0.0.1:18082`，3 分钟无请求关闭，15 秒请求超时、4 KiB 上限，接收最多一次精确 `POST /v1/chat/completions`；要求正确 bearer、预置模型、`Reply OK.`、`max_tokens=1`、`stream=false`，任何任务/工具/额外字段拒绝。仅保存不含 key/header/body 的成功/失败收据。它不调用 Keychain。
3. 旧 0.3.0 App GUI 选择预置 API，密钥框留空以复用对应 account，点一次固定连接测试；系统 Keychain 弹窗由本人处理。若要求重新输入或拒绝，记真实结果，不清库或换服务凑成功。完成后完全退出。
4. 运行 `node test/phase4/backend/upgrade-fixture.mjs prepare-inactive-api upgrade-20261125 before`。该明确的合成准备操作要求成功的本地 probe 收据、旧 App 的 completed `model.test` receipt、原合成身份/模型、全局暂停及代理关闭，只把 `active_model.protocol` 从 API 改回已 seed 的 Codex。不修改 generation、credential accounts、收据、用量或冻结；它不是一次实际 Codex GUI 登录。一次性审计文件保留，不覆盖。
5. 快照 `old-baseline`，保留该完整数据目录备份及摘要。退出后从最终自签名安装 App 打开同一规范目录，不恢复飞书、不启代理、不检测 Codex。退出后快照 `upgraded`，严格 compare；允许的仅是 messages 0→1 及非递减 UI revision，其他所有持久表/配置摘要/credential 引用逐行相等。实际旧 App 若已升级 messages 到 1，则要求保持 1。

```sh
node test/phase4/backend/upgrade-fixture.mjs snapshot upgrade-20261125 old-baseline
# 本人/主从最终安装 App 执行上述升级并完全退出
node test/phase4/backend/upgrade-fixture.mjs snapshot upgrade-20261125 upgraded
node test/phase4/backend/upgrade-fixture.mjs compare upgrade-20261125 old-baseline upgraded
```

6. 不变项 comparison 完成后，启动 probe `after`，新 App GUI 再选同一合成 API、密钥留空、一次固定测试，验证新签名环境实际能读同一专用 Keychain account。这个明确模型切换会正常改变 native generation/receipt，不能把该阶段快照混入升级不变性比较。记录实际 ACL/Keychain 结果、2 次 localhost 请求与 0 次真实模型。失败保留状态，不自动重试或重写测试 key。

每份快照将所有逻辑行保留在忽略的 `.local` 私有目录；CLI 只输出摘要/表计数。公开证据只取合成 fixture ID、摘要、比对结论和脱敏原生收据，不提交数据库、密钥、登录配置或真实 API profile。数据库快照不等于 Keychain 备份；降级应完整退出并恢复升级前目录，不用旧 App 直接打开新库。

## 其他原目标：最终包生命周期与 sleep / wake

在 `upgrade` profile 保持合成身份、全局暂停、代理关闭、Codex needs_check，正常验证同一安装 App 的单实例、关窗常驻、菜单恢复及退出后自有 worker/CLI/Codex 收敛。使用进程归属/可执行摘要记录；不能终止本人其他 SDK 或读取其私有环境。

无活动睡眠：先完全退出并 snapshot `before-sleep`，再启动该合成 profile；本人通过系统正常睡眠/唤醒一次，不改 pmset、不阻止睡眠、不发任何真实消息。恢复窗口，确认仍暂停且代理关闭，然后完全退出，snapshot `after-wake`。

```sh
node test/phase4/backend/upgrade-fixture.mjs compare-lifecycle upgrade-20261125 before-sleep after-wake
```

该比较要求 schema 相同、全局暂停/代理关闭保持、全部预算/冻结/任务/墓碑/UUID/游标/操作行不变，只允许非递减 revision 和快照时间范围内精确 +1 sleep / +1 wake，lastEvent 为 wake。计数来自生产记录，独立实际 macOS 事件/本人观察才证明真实睡眠，工具输出明确 `provesActualSystemSleep=false`。

带活动收敛与上述无活动观察分开。如果最终必要范围含活动 API / Codex 中止，主需另给“一个已批准新任务、最多一个新增推理回合、外部写入 0、工具至多 1、暂停后不恢复”的具体计划与额度，仍沿用上面的完整工具目录限制，不能承诺零本机工具。模型若在睡眠前已完成，记未覆盖活动，不反复消耗。睡眠由本人正常操作；不故意丢弃真实写入回执或制造 unknown 费用。真实请求已发出但 usage 不明时保留全部原冻结，不能因为子进程退出而退款。固定 `model.test` 不是 AgentRuntime 在途推理证据（其 API 路径也不加入同一个任务取消账本），不能用它替代。现有工具不会注入 sleep/wake、制造延迟模型或替换产品 IPC，带活动真实收敛仍待主最终许可及证据。

## 本轮最少检查与完成标准

新增八项有目的离线用例：合成种子/边界、生产启动迁移不变性、冻结/取消/UUID 负面、受限 inactive API 基线准备、暂停生命周期精确比对、生产 GUI 服务本机记忆回合、固定凭据请求匹配、任务/工具冒用拒绝。执行来源在 [准备收据](../../../evidence/phase4/backend/self-signed-preparation.json)；有重叠测试执行，不相加冒充更多独立覆盖。生命周期第一轮因测试尚未打开 message store 产生 0→1，严格规则拒绝；补齐“已升级后”准备后定向通过，首失败日志保留。

完成准备的标准是上述工具和方案可审阅、必要离线用例通过、A 对 B 独立源审。完成真实 6 / 7 / 8 则另需最终签名安装字节、实际 API / Codex 许可与调用、Keychain 和升级证据；生命周期等其他原目标也仍需各自直接证据。不能用本文或离线测试替代，当前均 `not_run`。不重复未变的历史业务全套，不重新发送或创建旧场景副作用。
