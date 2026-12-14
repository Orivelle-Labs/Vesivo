# Vesivo 第一阶段最终交接

完成后的简单验收见 [post-completion-review.md](post-completion-review.md)：补上 R15 回复前授权到期复核，新增回归后离线测试为 91/91；下文 90/90 是原阶段完成时的历史结果。新的真实读取与发送没有执行。

本交接包仅覆盖官方飞书CLI的本人账号消息接入，不包含第二阶段客户端实现。必要验收28/28、工程90/90、最终独立审查及严格gate均已通过；实际develop合并须以Git历史和会话交接记录确认。验收完成状态以 `evidence/phase1/acceptance.json` 及严格gate为准；开发分支合并须在全部必要真实验收与独立审查通过后进行，不推送、不打tag、不发布、不合并main。

## 实现与复用入口

- `FeishuCli`：固定官方v1.0.100，源码ac22a60a23d66c37d43a7ec6d9e99b99a4320356。明确定义身份/会话发现/历史分页/消息回查/文本发送及普通回复；参数数组+JSON stdin，不接受模型任意shell，不回退bot。来源及两个SHA-256在 `config/cli-lock.json`。
- `StateStore`：完整账号/租户/应用/配置绑定，SQLite事务保存消息与游标，messageId去重，不可变逻辑操作、持久UUID和发送收据；unknown不重发。首次消息作为不可回复基线。
- `MessagePoller`：固定截止、秒请求/毫秒消息、重叠窗口、完整分页、有界重试/退避/取消；失败不推进。当前开发入口的累计读取额度仍由主协调者记录，不宣称已有跨命令自动额度服务。
- `SendService`：精确本人许可、发送前记录sending、accepted/verified分开；回查ID/目标/本人/正文/父消息关系。本人其他消息保持self_unattributed，已知平台ID与账本吻合才是agent_echo。
- R14修复：`listMessages`动态投影仅允许非基线peer成为回复候选，agent_echo、自身未归因、system均false；SQLite原始资格位不迁移。unknown后续核对成代理消息也能立即收紧资格。该字段仍不等于对外发送授权。

公共类型在 `src/contracts.js`，精确状态/方法见 `state-contract.md`；研发入口为 `tools/phase1.mjs`、证据门槛为 `tools/acceptance.mjs`。GUI连接编排是后续规格，不是当前已实现服务。

## 真实证据与范围

同一本人账号、租户、内部OAuth配置及configInstance贯穿本阶段。原先缺少send-as-user，审批后新OAuth已exit0、missing为空，fresh本人状态及实际user_info核对发送scope与原读取scope。DPoP实际macos-keychain/L2、available；取得refresh token并曾观察自然access过期后的正常恢复，没有无限静默续期保证。

初次发现p2p268个/6页（228用户、40机器人），group404个/9页（401普通群、3话题群）；11-23因改测试目标刷新group为405个/9页。发现只代表该账号/过滤器/观察时刻的API分页耗尽，不承诺全部飞书UI会话，不代表已授权处理全部会话。

原选定目标曾读104/35条历史，139条原文与游标保留。换目标后使用独立状态：私聊151条基线（142text、2post/7image元数据），新群2条system基线。之后本人明确批准新目标的4条测试及有限验证读取：

|真实动作|数量/结果|
|---|---|
|普通发送/回复|私聊各1、群各1，共4条；每条一次、本人身份、普通回复，无unknown/重发|
|消息核对|6次getMessage，低于批准的最多10次；4个不同平台ID、4个不同持久UUID，4条均verified；两个parent对应正确|
|批准的新轮询|每会话2窗，总4次列表请求，最多200条/会话/窗；原cursor重叠3秒，含审批等待积压|
|新增与回流|私聊8、群2，共10；4条本批agent_echo、1条peer、5条self_unattributed。后两类不推断为手工发言|
|普通群读取补证|本批2条普通文本在增量历史/list窗口中实际返回；原system基线不改写，不声称是对方自然来信|
|新进程续读|第二窗新进程保留163个message ID、153条基线和4个verified发送记录，两个cursor推进|

用户批准前的dry-run和缺权过程保留，不能当作真实写入。当前真实发送只证明平台接受和本人/会话/正文/关系回查，不能推导对方收到或已读。

## 测量与限制

最终两窗口持续98,419ms，实际同会话起始间隔97,202/97,426ms，批准的最小间隔为10秒。这是人工串行验证条件，不能宣传为10秒发现延迟或实时推送。

4条本批测试的“平台创建→本机轮询完成”时差为30,686–105,727ms；6条等待积压约54分钟，分开记录，不混成正常持续运行延迟。包含刻意等待、串行发送/回查、本机与平台时钟差；仅测两会话，不推断更大规模。

消息API计数分阶段保留，不把身份/OAuth/SDK内部请求算成消息列表：原目标历史/诊断/续读19次list；新目标六窗19次list；最终获批两窗4次list，另有4次发送/回复和6次get。群发现的9次或初次会话发现15次另计。

没有真实限流、断网、发送中断或未知结果被刻意制造。90/90离线用例覆盖时间/同时间戳/分页新增/重复输入/断网恢复/SIGKILL/缺权/限流退避/unknown/账号隔离/自身回流及来源候选；它们明确是模拟。真实第二窗重复输入ID数为0，仅证明163-ID/基线持久续读稳定，不能冒称平台本次返回重复消息。

当前按创建时间补读，不完整追踪旧消息编辑/撤回；chat容器不展开话题内部全部回复。post/image仅元数据，未下载媒体；群普通文本证据来源为本批批准的测试。平台UUID一小时去重窗口不是永久恰好一次保证，本地记录与unknown核对仍必要。

配置目录与SQLite可按实例隔离，但官方CLI共享Keychain、加密文件及DPoP命名空间；同应用/同用户可能共享凭据，不称完全项目隔离。未logout/revoke、未重置Secret或降级安全策略；临时Secret交接文件已删除，不声称全机无明文痕迹。

## 文档、隐私与第二阶段入口

|内容|位置|
|---|---|
|当前验收总表|evidence/phase1/acceptance.json|
|真实发送及回查|evidence/phase1/real-write-20261123.json|
|最终新增/回流/测量/续读|evidence/phase1/final-message-verification-20261123.json|
|权限生效核对|evidence/phase1/send-scope-effective-20261123.json|
|历史基线/旧快照|message-read*.json、evidence/phase1/archive/|
|独立审查|docs/phase1/validation-review.md|
|详细开通、权限、鉴权、续期材料|docs/phase1/onboarding-materials.md|
|连接引导状态、文案和未来接口|docs/phase1/connection-guidance-spec.md|
|接口与状态|docs/phase1/handoff.md、state-contract.md|
|设计唯一来源|design/approved/ink-blue/vesivo-ink-blue-preview.html|

设计两HTML、五张效果图及原检查记录共8项已归档校验，原预览worktree未改。保持灰白/石墨/墨蓝及已确认结构，未构建前端。

真实ID、联系人、原消息、凭据、SQLite及原始收据只留未跟踪`.local/`，文件0600/目录0700；公开证据以盐化稳定别名关联。私有索引 `.local/evidence-index.json` 供有权人员复核，不能提交或导出原件。批准的4写与两窗口额度已执行完毕，不继续后台处理或扩大范围；后续新的真实验证要有对应许可，不重放本批。

## 复现与合并

在功能worktree中可无账号副作用运行：

```sh
node tools/phase1.mjs verify
node --test test/cli/*.test.js test/state/*.test.js test/validation/*.test.mjs
node tools/acceptance.mjs --check
node tools/acceptance.mjs --gate
```

真实命令见runbook；命令示例不产生许可，不直接重放本机已完成的发送。业务结果必须解析结构化状态，不能仅凭进程exit0继续；实际发送必须先核对持久verified状态。

功能分支：`feature/vesivo-phase1-feishu`。worktree：`/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase1-feishu`。主工作区：同工作区根的`Vesivo`，目标分支develop。CLI/state/validation三个子agent各有独立功能分支和worktree，已实际并行并显式集成，主独占真实账号操作。关键末次修复64af66d、独立R14审阅2511772；最终交付提交和显式develop合并SHA由会话交接及Git历史给出，避免文档自引用自己的commit。

最终合并仅在严格gate、必要真实证据与独立审查全部通过后执行`git merge --no-ff feature/vesivo-phase1-feishu`；不会合main、push、tag或发布。第二阶段未启动。阶段一没有要求用户继续准备的必需事项；后续客户端连接方式、分发/租户审批、GUI授权与模型配置按四阶段边界另行设计。
