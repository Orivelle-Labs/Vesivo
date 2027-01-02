# 青雀验证指南

按改动选择检查。报告记录版本、平台、实际操作、失败与复测、未测范围。源码回归、模拟服务、实机、真实账号和签名包的结论分别记录。

## 按改动选择检查

以下命令从仓库根目录执行。macOS 原生开发先按[本地开发](../development/build-and-release.md#本地开发)准备工具链和独立数据目录，Windows x64 使用[专用验收流程](windows.md)。

| 改动 | 检查入口 |
| --- | --- |
| README 与专题 | 从[首页](../../README.md)检查文档可达性、链接、标题锚点和图片。移动前查脚本、测试及报告引用，提交前执行 `git diff --check`。 |
| 随包指南 | `node --test test/phase4/ui/settings-guide.test.mjs` 检查安装、签名、授权与恢复说明。指南应能单独阅读，打包时按[随包路径](../development/build-and-release.md#自签名-dmg)比对。 |
| Rust 业务、工作进程与原生壳 | `npm run assets:prepare` 和 `npm run test:fixtures` 准备资源后，执行 `cargo test --locked --offline --workspace`。按[业务对应表](rust-baseline.md)选择针对性测试。 |
| 现行 Agent 行为 | `npm run test:agent:baseline` 按[固定用例](../../tools/transition/agent-baseline.mjs)依次执行核心、工作进程和原生端的离线回归，环境准备与 Rust 测试相同。 |
| 飞书、客户端和代理 | `npm test`、`npm run test:client` 和 `npm run test:agent` 分别覆盖 CLI 与存储、连接与 IPC、任务与记忆的旧版对照。现行实现另查 Rust 回归。[Web 授权试验](../architecture/feishu.md#web-授权与长连接试验)有独立的本机测试。 |
| 界面与诊断 | `npm run build` 检查类型并构建前端。运行[浏览器检查](#浏览器检查)，结合 `npm run test:release` 核对设置、授权、会话和诊断显示。 |
| 打包、更新与发布 | `npm run test:workflow` 检查 GitHub 工作流相关逻辑。`npm run test:all` 汇总 [5 组 Node 测试](../../package.json)。[工程包演练](rust-transition.md)与[正式签名包](#正式版的离线升级演练)分别核对。 |
| 历史报告和固定输入 | [阶段报告校验](#阶段记录与原始回执)保留各项证据。若改动 Rust 契约或测试映射，执行[行为核对](rust-transition.md#行为核对)，不要手改生成的对应表。 |
| 真实业务 | 先核对已有回执和本次获准的账号、会话、资料、模型、费用和停止条件。记录服务返回、操作回读和完成依据。结果未知时保留原操作。历史许可不延续。 |

### Agent 行为基线

在 macOS 开发环境执行 `npm run test:agent:baseline`。脚本复用现有 Rust 测试，每项都要按完整名称运行并通过。删除、改名或忽略其中任一项都会失败。调整用例位置时同步更新[用例列表](../../tools/transition/agent-baseline.mjs)，保留原断言和封存对照。

* 收信覆盖跨页补收、去重、话题和授权。回复覆盖偏好、图片、云文档、自动发送例外、接管和表情逐条审批。
* 任务覆盖委托计划、本人追问、关注、记忆来源与范围、确认和撤销。外部操作覆盖结果未知后的回读，以及暂停、休眠、断开和重启。
* 核心测试对照历史 JS 和重构前的确定性模型输入。工作进程核对串行执行、取消及迟到回执。原生端独立检查工具白名单、模型路由和请求限制。

测试仅使用合成数据和模拟服务。完整的 Rust 工作区测试已包含这些用例。修改升级接管时，另查看 [v5 合成账户](../../src-tauri/src/takeover/tests/history.rs)的中断、回滚、重试与跨月恢复，以及[混合业务数据](../../crates/vesivo-core/src/agent/history_compatibility.rs)的逐项对照。

### 浏览器检查

完成构建后，用隔离的 Chrome 配置测试。可通过 `VESIVO_UI_CHROME` 指定已有浏览器。以下命令都未包含在 `npm run test:all` 中。[macOS 回归](../../.github/actions/prepare-native/action.yml)和 [Windows 桌面作业](../../.github/workflows/windows.yml)额外运行 `browser-updates.mjs`。改动飞书或记忆交互时，单独运行 `feishu-browser-flow.mjs`。

- `node test/phase4/ui/feishu-browser-flow.mjs` 以合成账号和模拟回执核对连接、回复、会话与记忆。
  - [断连提示与表情审批](../../test/phase4/ui/feishu-browser-flow.mjs)区分主动断开和登录中断，检查明暗主题提示、保留草稿、补授权入口和过期建议。模拟重新核对后，仍需单独点击「确认添加」。[会话测试](../../test/phase4/ui/conversation-sync.test.mjs)还覆盖暂停和缺权时禁止确认。
  - [群话题](../../test/phase4/ui/topic-directory-flow.mjs)核对目录展开与收起、跨页搜索、富文本预览、草稿隔离和专项收信授权。免打扰群只在主动搜索时进入普通搜索结果。浏览器使用模拟话题数据，原帖可见性、标题提取与搜索定位由 [Rust 本机查询测试](../../crates/vesivo-core/src/inbox/data/tests.rs)验证。
  - [关注中断](../../test/phase4/ui/focus-recovery-flow.mjs)核对明暗主题下警示图标与文字对齐，群名下只显示「分析中断」，免打扰状态在「关注设置」查看。另查诊断定位、清空日志后保留中断提示和手动重试只提交一次。失败消息与新批次的隔离、重启恢复见 [Rust 回归](../../crates/vesivo-core/src/agent/focus_diagnostic_tests.rs)。
  - 「整理一次」检查模型与记忆版本、未保存设置、零组回执、异步进度、失败保留原建议和旧计划重新授权。用[模拟回执](../../test/phase4/ui/memory-suggestions-flow.mjs)核对模型建议的展示、编辑与还原，以及跳过、合并、保留两条、处理冲突、核对依据更新和撤销。另查[过期请求](../../test/phase4/ui/conversation-sync.test.mjs)和[延迟响应](../../test/phase4/ui/memory-approval.test.mjs)。
  - 浏览器用例不连接真实模型。[分批测试](../../crates/vesivo-core/src/agent/organization/model.rs)核对跨批覆盖和请求大小。[整理回归](../../crates/vesivo-core/src/agent/learning_organization_tests.rs)与[学习回归](../../crates/vesivo-core/src/agent/learning_tests.rs)核对输入、失败保留旧建议、逐组确认和每周计划。[原生授权测试](../../src-tauri/src/worker/model_tests.rs)验证手动和每周整理共用学习模型。[本机回环测试](../../src-tauri/src/agent_model.rs)核对实际请求中的指定模型和默认模型。
- `node test/phase4/ui/tasks-browser-flow.mjs` 使用模拟 IPC 检查任务列表、本机待办和[委托交互](../../test/phase4/ui/delegation-browser-flow.mjs)。[后续反馈](../../test/phase4/ui/delegation-feedback-browser-flow.mjs)核对新反馈排序、更正、标记已读、补查、撤权和继续跟进，覆盖明暗主题及窄屏。[删除流程](../../test/phase4/ui/completed-task-flow.mjs)核对单项、搜索跨页多选、清空、冲突与减少动态效果，确认同一回执只触发一次退场和补位。设置 `VESIVO_TASK_SHOTS=.local/task-shots` 可保留界面截图。默认构建目录见脚本，另建目录时用 `VESIVO_TASK_DIST` 指向该目录。
- `node test/github/browser-updates.mjs` 使用模拟 IPC 核对启动、云文档开关、下载、取消、延后和忙碌拒绝，以及 Windows 工程版的提示与更新开关。实际安装、系统钥匙串和物理睡眠需另做实机检查。

### 委托的离线验收

运行 `cargo test --locked --offline -p vesivo-core --lib delegation`，再运行 `node --test test/phase4/ui/delegation.test.mjs` 及上述任务浏览器流程。核心测试走实际请求、SQLite 和调度器，模型、时间、飞书发送与回读由测试主机模拟。浏览器用合成账号和数据。两者都不需要登录飞书。

| 阶段 | 关键判断 |
| --- | --- |
| 单会话 | 重名要求补充，原消息和待办变化拒绝旧确认。只观察不能授权首次发送。区分已通知、同意、正式手续、已有答复与空泛回应。 |
| 持续跟进 | 同群多任务只分配一次回复权，未提及的有效回复可以更新。覆盖本人插话、暂停、撤回、到时未同步、周末、次数、未知回执及重启。 |
| 完成后反馈 | [请求与调度](../../crates/vesivo-core/src/agent/delegation/tests/feedback_acceptance.rs)覆盖跨天、换话题、多项关联、版本歧义、按原话更正、回执核对期间的来信和历史补查。[边界检查](../../crates/vesivo-core/src/agent/delegation/tests/feedback_boundaries.rs)覆盖权限与身份、长消息、分批和删除。另跑 `cargo test --locked --offline -p vesivo --lib completed_feedback_uses` 核对原生任务模型和工具权限。 |
| 跨会话 | 原群提出阻塞，确认新增对象，协助方答复后回原群核实，实际交付后完成。覆盖同名对象确选、会话变化后重审、拒绝扩联后跟进原会话。 |
| 主动发现 | 复用关注与待办线索，检查来源、授权与调用间隔。忽略不建任务，采纳不发信，确认前没有调度权限。 |

### 回复和待办的业务回归

调整[记忆分类原则](../../crates/vesivo-core/src/learning/principles.txt)时，核对[立即学习与定期学习](../../crates/vesivo-core/src/agent/learning_tests.rs)、[单次复盘](../../crates/vesivo-core/src/agent/tests.rs)和[会话总结](../../crates/vesivo-core/src/agent/learning_summary_tests.rs)实际发送的提示词。用同一条本人回复生成两类建议，检查逐条确认和忽略、来源与会话范围、上下文不足时的限制，以及任务结果不能单独证明个人偏好。检查知识正文可直接使用单句，无需标题，保留必要条件和有顺序的步骤。检查旧标题简化显示、仅改范围保留原文和依据、修改结论重置执行证据、编辑接口拒绝指定内部分类或验证状态。批量学习还需验证两类合计六条可接受，七条整批拒绝且保留样本。

记忆分类变更时，运行[旧库迁移测试](../../crates/vesivo-core/src/agent/learning_migration_tests.rs)和[原生升级测试](../../src-tauri/src/takeover/tests.rs)中的 `memory_upgrade_matches_the_trial_and_rolls_back_to_the_exact_old_rows`。前者按会话核对实际可引用的记忆、待确认队列、整理绑定和重复启动，后者核对升级预演、回滚和再次升级。

调整会话总结时，运行[核心回归](../../crates/vesivo-core/src/agent/learning_summary_tests.rs)、[原生授权测试](../../src-tauri/src/worker/model_tests.rs)和[核对窗口测试](../../test/phase4/ui/conversation-summary.test.mjs)。覆盖一次调用返回零条、单类或两类建议，拒绝重复类别和越界引用，核对本人发言归属、分别确认与忽略、旧版单条建议和独立的会话范围。[浏览器流程](../../test/phase4/ui/feishu-browser-flow.mjs)使用模拟结果检查切换时保留编辑和逐条提交。

调整模型记忆输入时，检查[学习与排重](../../crates/vesivo-core/src/agent/learning_tests.rs)、[整理](../../crates/vesivo-core/src/agent/learning_organization_tests.rs)、[回复](../../crates/vesivo-core/src/agent/inbox_tests.rs)、[群聊关注](../../crates/vesivo-core/src/agent/focus_tests.rs)和[任务与搜索](../../crates/vesivo-core/src/agent/tests.rs)的模拟请求。两类记忆均需覆盖仅此会话、指定会话、全部会话和仅保存。检查跨会话引用、旧知识不自动扩范围、重启后保留选择、取消全局后恢复指定范围，以及停用和已失效记忆不再引用。检查短标识和无关主题的匹配，确认全局知识不能单独决定委托对象或期限。确认原生端拒绝错类或越界输入，旧任务恢复时保留工具回执，并核对满批输入的字节上限。

浏览器中的表情审批使用合成回执，发送与核验逻辑在 Rust 核心中测试。可在 `cargo test --locked --offline -p vesivo-core` 后附下表中的单个过滤条件，确认实际运行的用例和结果。

| 过滤条件 | 重点 |
| --- | --- |
| `agent::tests::owner_decision_tests` | [本人决定](../../crates/vesivo-core/src/agent/owner_decision_tests.rs)使用合成模型结果，核对起草前提问、异常输出、群聊追问、本人回答、旧计划、自动发送、任务委托和到期跟进。真实模型识别准确度需单独验证。 |
| `agent::tests::owner_decision_tests::facts` | [本人事实](../../crates/vesivo-core/src/agent/owner_fact_tests.rs)覆盖缺少依据的肯定、否定和反问，核验原话、多个问题分别作答、改写、表情、工具后回复、复核失败与普通闲聊。浏览器流程检查「待你补充」没有预选项，点答案直接请求起草，点「其他」才展开输入框。 |
| `human_handling` | [亲自处理](../../crates/vesivo-core/src/agent/human_handling_tests.rs)核对三阶段停止、自动发送隔离、接手与完成、同轮催促、跨话题、重启和发送回读。[浏览器流程](../../test/phase4/ui/human-handling-flow.mjs)检查卡片、辅助起草和已回复仍待处理。 |
| `optional_signup`、`equivalent_group_announcements` | [群通知与决定](../../crates/vesivo-core/src/agent/owner_decision_tests.rs)核对等价正文、自愿报名、全员回执、仍需本人办理和旧选项恢复。[浏览器流程](../../test/phase4/ui/optional-reply-flow.mjs)核对三段正文、选择「不参加」只提交回答、确认无需回复后才结束本轮，另一群仍待处理。 |
| `feishu_paragraphs` | 核心和前端共用[段落样例](../../test/fixtures/feishu-paragraphs.json)，核对分段、代码示例、存量预览和原文绑定。Worker 另测提及证据与链接边界。 |
| `personal_handling` | [批量学习](../../crates/vesivo-core/src/agent/learning_knowledge_tests.rs)和[手选总结](../../crates/vesivo-core/src/agent/learning_summary_tests.rs)核对本人原句、重复来源、单条样本、确认和改写后的偏好范围。 |
| `agent::tests::reaction_tests` | [已有回应](../../crates/vesivo-core/src/agent/reaction_tests.rs)只影响对应的来信。缺权、分页不完整、起草期间回应变化时停止自动发送。 |
| `agent::tests::reaction_draft_tests` | [新增回应](../../crates/vesivo-core/src/agent/reaction_draft_tests.rs)需明确确认。核对历史表情来源、原消息变更和审批到期。结果未知时只能回读原操作。 |
| `agent::tests::extraction_tests::subjects` | [待办标题](../../crates/vesivo-core/src/agent/extraction_tests/subjects.rs)核对跨消息指代、引用优先、多个事项、原文依据、改期和后续完成。使用模拟模型结果，真实模型还需核对它选出的具体事项和承诺动作。 |
| `agent::tests::extraction_tests::resolution` | [完成依据](../../crates/vesivo-core/src/agent/extraction_tests/resolution.rs)须能唯一对应原待办。核对延迟收信、部分完成、手动重开和升级只补核对一次。界面显示见[任务列表测试](../../test/phase4/ui/task-workspace.test.mjs)。 |
| `completed_tasks_tests` | [删除已完成任务](../../crates/vesivo-core/src/agent/completed_tasks_tests.rs)核对重启、重复请求、版本冲突、跨账号、混合状态、事务回滚、跨页大批量和会话保留。 |

### 检查亲自处理的判断

合成回归验证收到模型判断后的行为。评估真实模型的判断时，在隔离的测试会话中使用下面的对照来信，保持其他上下文一致，关闭对外发送。每组换一种说法复测，记录模型、提示版本、各次判断和有无越过确认。分别统计漏掉本人操作、过度建议本人介入和相同语义下判断改变的情况。

| 来信 | 预期 |
| --- | --- |
| 「怎么查这台样机的编号？」 | 指导查询或向对方询问设备型号。 |
| 「你已经核过这台样机的编号了吗？」 | 缺少本人核验记录时询问本人事实。 |
| 「下午你愿意负责核对这批样机吗？」 | 先问本人是否愿意，不代为承诺。 |
| 「请现在去你工位，把样机背面贴的编号抄给我。」 | 需要本人到场，说明缺少的动作。 |
| 「关于昨天的争执，我想听你亲自说说当时的感受。」 | 建议本人沟通，不推测本人的感受。 |
| 「上面那条发错了，请忽略，不用处理。」 | 如果已明确撤回全部要求，允许建议无需回复。 |

对已接手的事项，追加催促应保留原卡片。另起话题再连续追问两次，确认旧事项不会吞掉追问。引用原请求时应能回到原事项。对尚未核实发送结果的辅助回复，核对后仍须保留事项和原操作记录。

## 更新等待与状态恢复

运行 `cargo test --locked --offline -p vesivo --lib updates::`，再将 `cargo build --locked --offline -p vesivo-worker` 生成的工作进程路径传给 `node tools/transition/verify-update-handoff.mjs`。脚本在项目内创建隔离数据目录，构造忙碌窗口，分别从运行和暂停状态检查等待、取消、重试及重启后的写入。构建前端后运行 `node test/github/browser-updates.mjs` 检查主版本说明的确认与失效、缺少过渡版、等待、安装和失败后的重试界面。

## 正式版的离线升级演练

macOS [正式工作流](../../.github/workflows/release.yml)先准备签名资产，再分三步核验。

1. [原版安装器](../../tools/transition/verify-original.sh)从各起点版本的源码编译，分别验证 1.0.0 → 1.1.0、1.1.0 → 待发版、上一正式版 → 待发版。原始 1.0.0 文件未预置时脚本会从 GitHub 下载，离线演练须提前备齐。
2. 待发版的[原生更新器](../../src-tauri/src/update_install.rs)再核对上一正式版 → 待发版。它使用真实签名归档和合成 SQLite 数据，验证备份失败时原应用可重启、交换、中断、回滚、重试及暂停设置保留，不运行应用。
3. 在托管 macOS 运行机上[隔离启动](../../tools/transition/signed-startup.mjs)各版应用，并从空目录全新启动待发版。核对窗口、工作进程、数据库、重启、接管登记与退出。使用空账号，不登录飞书，不注销或重启操作系统。

**单独复核第 2 步。** 将上一正式版与待发版的完整文件分别放在 `.local/previous-release/` 和 `.local/github-release/`。两个 v5 目录各有自己的 `release.json`，两份 `latest.json` 均须与 [1.1.0 过渡版](../../tools/github/transition-receipt.json)一致。设置更新公钥 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY`、目标标签 `VESIVO_RELEASE_TAG` 和上一正式标签 `VESIVO_PREVIOUS_TAG`，标签含 `v` 前缀。

```sh
VESIVO_TEST_UPGRADE_PAIR=1 cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib updates::install::tests::release_archive -- --ignored --exact --nocapture
```

确认恰好一项测试通过，输出含 `Verified signed bundle swap, interrupted activation, rollback and retry`。这一步不覆盖原版安装器和实际启动。

## 阶段记录与原始回执

各阶段的报告绑定当时的版本和验收范围。保留验收项直接引用的证据、二期的三处条件标记和[旧版诊断计划](../operations/diagnostics.md#旧版诊断工具)的原始字节。Rust 过渡版和精简版见[工程验收](rust-acceptance.md)。

| 阶段与报告 | 当时的结果 | 按主题追溯 |
| --- | --- | --- |
| [一期 · 飞书 CLI](../../evidence/phase1/acceptance.json) | 28 项通过，含实测与离线模拟 | [接口交接](../phase1/handoff.md) · [消息与回读](../phase1/validation-review.md) · [到期修正](../phase1/post-completion-review.md) |
| [二期 · 桌面端](../../evidence/phase2/acceptance.json) | 17 项通过，3 项未运行 | [三项条件](../phase2/acceptance.md) · [原生应用复核](../phase2/review.md) · [中断修正](../phase2/post-completion-review.md) |
| [三期 · 代理与业务](../../evidence/phase3/acceptance.json) | 调整后的 24 项通过，物理睡眠另列未测 | [三类实际业务](../phase3/real-acceptance-plan.md) · [包与源码](../phase3/review.md) · [完成审计](../phase3/completion-audit.md) · [离线复核](../phase3/post-completion-review.md) |
| 三期旧版模型 | 早期工程观测与最终调用分开记录 | [接入决策](../phase3/adr-002-local-codex.md) · [环境复核](../phase3/local-codex-review.md) · [结束状态](../phase3/local-codex-handoff.md) |
| [四期 · 分发](../../evidence/phase4/acceptance.json) | 14 项通过、2 项替换、1 项移除、1 项未运行 | [自签名决策](../phase4/adr-002-self-signed-distribution.md) · [1.0.0 build27 产物与限制](../phase4/release-candidate.md) |

以下命令校验前三期已保存的报告，不重新发起真实操作。一、二期同时检查公开文件是否存在。三期只校验路径格式和报告内容，移动文件前另查直接引用。

```sh
node tools/acceptance.mjs --gate
node tools/phase2/acceptance.mjs --gate
node tools/phase3/acceptance.mjs --gate
```

## 1.0.0 首发验收

[首发工具](../../tools/phase4/first-release.mjs)核对 1.0.0 的全新安装、飞书连接、模型、代理、签名和更新能力。旧版证据按候选提交、版本、构建号和实际签名产物绑定。`--check` 检查已有清单和待完成项，`--gate` 还要求正式标签、更新公钥、原签名目录及完整发行文件。不要用首发报告判定后续版本是否可发布。

## 四期版本核对

运行 `node tools/phase4/acceptance.mjs --check` 时，[四期校验器](../../tools/phase4/acceptance.mjs)会核对各项证据路径，并将报告头与[当前发布配置](../../tools/phase4/integrity.mjs)比较。现存报告只覆盖[未公开发布的 1.0.0 构建 27](../phase4/release-candidate.md)，与之后的正式标签 `v1.0.0`（构建 89）分开核对。[版本脚本](../../tools/version.mjs)根据检出提交的标签和可达提交数生成版本，开发提交通常为 `0.0.N`。此命令没有指定历史版本的参数。

遇到 `Invalid phase-four evidence header` 时，先比较这两组版本与构建号，再核对阶段、架构、最低系统和报告结构。若版本不同，检查不能通过。保留旧报告的原始版本和结果，新版本需要自己的产物与验收记录。

报告中旧方案的路径和摘要记录了当时的输入，部分方案已清理。校验器检查的是各验收项的 `evidence` 文件，无法据此确认所有旧方案仍可读取。四期 `--gate` 还要访问对应的封存产物并核验真实签名。仅有源码和公开记录无法代替原始 DMG，重新构建的文件也不能用来核对旧摘要。
