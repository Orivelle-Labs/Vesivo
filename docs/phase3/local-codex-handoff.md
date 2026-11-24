# 本机 Codex 与第三阶段最终交接（已完成）

三个真实业务场景均已完成：B由实际责任人回执与模型完成，A实际正文→模型→原私聊唯一有来源回复严格回查，C真实选时→唯一日程/既定邀请→原群结果均核验。A/C最后由本人明确GUI确认完成，零新增调用；邀请建立不代表对方接受。详细来源、计数及历史失败见[本轮记录](real-preparation-20261124.md)首节和[公开证据](../../evidence/phase3/real-preparation-20261124.json)顶层。

当前功能分支 `feature/vesivo-task-budget-control`，运行/交付来源 `7640951ef39d64d185ec05c67bc5937b03801a08`。交付[应用](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/deliverables-wait-history/Vesivo.app>)，原生[副本](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/native-wait-history-acceptance-app/Vesivo.app>)，数据沿用本轮client，旧包/数据/账本均保留。实现已显式no-ff合并develop，实际SHA `3205b1484812e51b7743d35ccb6ad70b0d56577b`（原develop4300b6a＋功能提交aefac8f，合并树相同）。本人明确将真实sleep/wake改为非阻塞暂缓项，该子项仍未运行；其余必要验收、独立审查及严格gate已通过，第三阶段完成，不合main，不push/tag/签名公证/发布。

最终Node540/540于764全套新跑；Rust80通过/1原忽略保留cded同字节Rust来源；最终包内worker子集3/3不累加。最终前端/原生构建和两包主/独立静态0，task budget/low/等待摘要/历史说明/来源提示均已集成、非作者独立审阅0；最终公开8文件由C独立只读终审0阻塞。

setup30/30、固定3/3已满；共同模型26/35（含固定3）、工具18/35。飞书53产品入口、身份47、分页10，非HTTP计数。私聊120k及累计模型12经明确同意并保存，已报告32419/冻结63418，模型12/12满；群模型11/24、工具10/10，已报告37761。业务已报告70180，冻结不当实耗，费用未知。当前全局暂停、代理关闭，自有SDK0，其他6个桌面SDK排除且未触碰。

本人已完成菜单恢复，并明确“真实睡眠唤醒作为暂缓项不影响本阶段目标完成”。该项保持not_run、非阻塞；其余条件保持，最终审计见[completion-audit.md](completion-audit.md)。后续这项暂缓验证可在应用保持运行时由本人正常睡眠/唤醒，核对任务/删除墓碑/预算冻结/暂停不变及无重复外部动作；不改系统设置，也不需要重做业务或消耗新SDK/飞书调用。

## 历史交接原文（各自截点）

以下完整保留旧交接。旧“当前”“尚待授权”“未启动”只对应该历史截点，不覆盖上述实际状态。

### 本机 Codex 接入交接（第三阶段未完成）

最新状态以[2026-11-24实际记录](real-preparation-20261124.md)为准：本人批准私聊阈值80000、保留40000未知冻结，并恢复七项补权。实际5c0完成GUI核对21/保存22及原私聊真实模型工具链；回执任务已由实际peer新消息驱动完成，发送恰1次且严格核对，真实工具结果也已返回模型。现setup22/30、fixed3/3、模型9/20、工具4、已报告12817 token，剩余私聊模型池3/群8。f7bf来源标签修复包已构建并独立静态审查0，未启动；新发现本地完成步骤记录问题正在修复，完整第三阶段未完成。七项当前等待本人通知审批通过，未取得新grant，不再等待新增token许可。以下1bf/0274等均为历史截点。

1bf2378诊断包来源为`1bf23786e2f381ef4e1e7e251e481a876637c724`：JS329/329、Rust71通过/1忽略（72唯一）、随包worker子集3/3及生产构建、独立静态包和公开记录复核均有来源。它曾实际启动并显示安全协议诊断，尚未成功处理工具。旧d668及各旧包、数据、用量和用途锁保留；新的取消收尾修复与产物另记，不把旧实际结果当新包重验。

本轮实际运行的5c0b35a取消收尾修复包的原生摘要为`afcb4e6961a26b3a3481edd278c8c201fafaa74b8781b9399039d2cf84060f7e`，资源清单摘要为`6b25b51a10cbf03f26c7e8cc2632b988566ebe63831e5ba69ec06b76e4d60214`。Rust在获准的本机loopback离线环境73通过/1原OS忽略（74唯一），初次受限环境66通过/7失败/1忽略的日志保留，未修改源码后重跑通过；JS329及包内worker子集3保留同字节1bf来源，未重复测试。交付与验收包链接、失败分类和下一步待批额度见实际记录；核对余10次仍有效，不再申请提高核对上限。

2026-11-23：已实现API和本机Codex两种模型接入，完成源码回归、生产构建、包核对、原生界面观察及独立工程审查。没有进行真实Codex登录核对或模型推理、真实飞书访问。第三阶段必要真实项保持未完成，不合develop/main、不推送或发布。

#### 分支与产物

- 总功能分支`feature/vesivo-local-codex`，worktree `/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent`；当前交付的产品代码来源为`0274f00c3fc35e6908c752981d189a59908bdcb8`。其后的本交接/证据更新不改变包内代码。
- A运行时`1bf2889`及用量修复`3cb5578`，B原生最终`2f4f17d`，C界面`bf8a1c2`及状态保留`318e4b0`，均从独立分支由主显式no-ff集成。独立审查见[记录](local-codex-review.md)。旧worktree、API切片分支/产物、私有材料均保留。
- **develop合并SHA：无。** 本阶段尚缺真实必要验收，不提前合并；未合main、push、tag、签名公证、发布或部署。

交付应用：[Vesivo.app](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/deliverables-codex/Vesivo.app>)。原生验收副本：[Vesivo.app](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/native-codex-acceptance-app/Vesivo.app>)。隔离数据位于同worktree的`.local/native-codex-acceptance`。验收副本仅Info.plist增加该数据路径和`/usr/bin:/bin`；交付副本没有LSEnvironment，不重定义HOME/CODEX_HOME。

|内容|0274f00历史包|
|---|---|
|原生SHA256|`54611adce51a09e29ec85dac751abfbc1fc38e7e4f1747ba2cd34c40fc11c9cb`|
|27项资源清单SHA256|`91db53f01596b83d7acf65001ec3d7e394ff690e794cf81a15122cac922c261a`|
|版本/平台|0.3.0；arm64；最低声明macOS15；实际观察macOS27.2.1，未实测15|
|运行资产|Node24.18.0、官方飞书CLI1.0.100、18份审阅worker源及固定配置；全包31常规文件，3个声明可执行入口|
|构建|vue-tsc、Vite、locked offline release.app，未签名；无Vite/源码/开发PATH依赖|

旧`.local/deliverables/Vesivo.app`及`.local/native-acceptance-app/Vesivo.app`是API切片的保留产物；其258/26及旧摘要见[历史交接](handoff.md)，不能与本表混用。

#### 支持范围与使用

设置的“模型连接”内保留API页签，新增“本机Codex”。检测只查看已知安装位置；此轮实际检测到ChatGPT内置程序，但没有勾选登录核对同意。当前唯一兼容目标为`/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`的`0.171.0-alpha.13`（官方源码`581161ab41e643d942e1e1b5f561034060bf18e3`）。不是任意PATH程序/包装器；无法满足版本或配置约束时明确unsupported，不安装、升级或修改默认配置。

本人明确允许后，核对既有ChatGPT登录及可用模型，显示已知全局指令来源/摘要；本人接受来源并保存模型。不输入API Key，也不提取/复制登录token；保存不推理，固定最小测试单独同意。API-key登录不冒充订阅，重启后需重新核对Codex就绪。模式/模型/配置/主体/程序内容变化会令旧策略需要重新审阅，用量不重置；只切页签/检测不会使活动API配置失效。相同状态事件不重置正在编辑的草稿或审批。

本机接入仍把必要上下文发送到Codex连接的服务，订阅额度与模型可用性由该服务决定，不代表离线模型或保证免费。正常认证读取、续期、必要元数据/临时别名维护需本轮许可；未知受管配置、`.env`、无法禁用的额外执行工具等保守拒绝，不自动清理用户文件。全局AGENTS可能影响请求，不能作为Vesivo事务授权。

Rust持有专属App Server stdio进程，worker/renderer不获得任意可执行路径、argv、shell、模型密钥或认证token。每次使用新ephemeral thread，固定10个Vesivo工具；收到准确用量和首个动态工具后先停止并确认进程/stdio退出，才向运行时交付计划。Vesivo执行获准工具，下一独立回合带入真实结果。启动要求/有效配置双核对、固定catalog/skill-discovery限制和macOS子进程profile共同限制隐式能力；仅靠只读sandbox或提示词不算隔离。详见[ADR 004](adr-002-local-codex.md)。真实服务是否兼容尚未验证。

Codex的token设置是按真实用量停止下一轮的阈值，单轮可超过；没有已证实的输出token硬限。每轮先冻结剩余额度，完整usage到达才释放冻结并记实际值，缺失/矛盾/中断则保留冻结、工具不执行、等待本人。冻结不说成实耗，modelCalls是Vesivo回合而非上游HTTP次数，官方内部重试不能宣称已禁用。API的原输出限制与预留语义保留，不捏造金额费用。

#### 验证来源

|来源|当前实际结果与边界|
|---|---|
|源树离线|300/300，失败/取消/跳过0；原一期91+二期63保留，三期146；全部合成资料，无真实模型或飞书|
|Rust默认|43通过、0失败、1明确忽略；含严格stdio替身、schema3→4、模式/主体/配置变化、取消/回收、用量和IPC边界|
|OS沙箱例|上述忽略项另行1/1通过；外层工具sandbox不支持嵌套，实际经本轮批准在外层之外用项目内合成目录验证。自身同exe/其他子程序/Git启动及插件/缓存/外部写拒绝，专属scratch/精确auth临时文件/rename/锁/别名允许。未启动真实Codex或触及真实认证文件|
|前端与构建|vue-tsc、Vite及arm64 locked offline release.app通过；CSS仍为`index-D3jN2lhf.css`，未改设计token/结构|
|静态包|主门槛及A独立只读核对通过，27资源/18源/锁/原生嵌入清单一致，无额外目录、symlink、开发dylib或交付测试环境；静态不等于启动|
|包内实际worker|包内Node及worker、系统PATH，3/3；是300项中同一子集在交付代码上重跑，不累加为303|
|新版原生直接观察|生产URL；空账号/暂停；浅色API卡、浅/深色Codex卡；点击检测显示固定程序；登录同意未勾选、核对/测试均禁用；Cmd-W隐藏后重新打开恢复；GUI退出观察到App quit；记录worker PID已不存在，owner锁移除。没有全局进程清扫声明|
|独立工程审查|A审B/主及最终包，B审A/C，C审主/A用量；6项发现均修复/独立复核，未关闭代码阻塞0；不替代实际模型与业务验收|
|本轮真实调用|Codex登录/元数据服务启动0，模型推理0，飞书身份/发现/消息/文档/日历0；无真实Keychain读写/授权操作。一次测试隔离偏差见下文，不因此写成“从未触及真实配置”|

详细计数/边界见[新增证据](../../evidence/phase3/local-codex.json)和[总表](../../evidence/phase3/acceptance.json)。总表结构/隐私check须通过；phase3完成gate应因真实核心项和原生剩余项未完成而失败。

一次preflight fixture错误越过自有fixture根，可能读取真实祖先Codex配置；没有输出其内容，没有启动Codex服务/Keychain/模型。83b38aa已将测试祖先遍历截在自有根并短路系统/MDM读取，自有父目录陷阱回归及独立复核通过。首次OS profile例也确实失败于auth临时路径，修正后重新验证通过。两者如实保留于[审查记录](local-codex-review.md)，不隐去先前失败或把测试隔离说成始终成立。

#### 未完成与下一步

仍需本轮具体许可及资料：实际Codex订阅登录/模型/动态工具往返；实际所选模型参与飞书文档回复、承诺后续与会议邀请三场景；受控私聊/普通群各一条原生链路；配置后的任务/记忆/审批/接管GUI；本人辅助菜单栏恢复及真实sleep/wake。没有这些证据不标记阶段完成、不合develop。完整有限范围见[真实验收计划](real-acceptance-plan.md)，旧许可不继承。

后续仅对空账号副本探查了菜单可访问性：此次Vesivo应用AX树显示普通应用菜单，没有暴露状态栏图标，因此未点击状态栏恢复/暂停，已退出副本。重新激活窗口的既有结果不代替菜单栏结果；此项仍需本人辅助，不能把本次探查记为通过。

也可先只批准一次本机Codex核对，30秒内读取既有登录/必要配置/全局指令来源、正常续期及模型元数据，不推理、不访问飞书；核对结果仅用于准备后续选择，不自动批准模型测试。任何实际推理或飞书范围继续等本人明确许可，不因等待时间变成已授权。

先行范围后来已获准并调整为核对12次/固定测试3次、取消整体时间窗口；详见当前[真实验收计划](real-acceptance-plan.md)。它只验证登录/固定文本接入，不替代动态工具或三场景；转完整计划须另获明确范围，并扣减先行已耗推理，不重复成功请求。

构建/GUI/恢复见[开发说明](development.md)。`native.sqlite` schema4保存非敏感模式/指纹/收据，API密钥只在本应用专用Keychain，Codex原登录不复制；`client.sqlite` schema2及账号消息库保持任务/策略/用量/unknown/去重。暂停/接管/撤销/睡眠/退出停止新动作，未知副作用只核对不重发；清正文保留防重放摘要，删除Vesivo配置不logout/revoke Codex。第四阶段签名公证、安装升级和正式分发未开始。


### 17:43 协调等待截点（历史）


当前实际状态以[本轮记录](real-preparation-20261124.md)首节及[公开证据](../../evidence/phase3/real-preparation-20261124.json)顶层为准。B回执已真实完成；A实际正文已读取但回复未发送，私聊63418未知冻结保持；C已实际发送并核对群协调，正等选定责任人的真实选时，尚未创建日程/邀请。七项补权已完成应用与本人授权，原生实际grant核对成立。

当前代码/运行包来源 `cded47ea99c8d7f49d3381e73a84d0669f961f82`，功能分支 `feature/vesivo-task-budget-control`。交付[应用](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/deliverables-task-budget-low/Vesivo.app>)，原生[副本](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/native-task-budget-low-acceptance-app/Vesivo.app>)，隔离数据复用本轮client。摘要见本轮记录；旧包/数据/账本均保留，develop合并SHA无，未合main/push/tag/签名/公证/发布。

最新工程为Node531/531（84c同字节JS来源）、Rust80通过/1忽略（cded全套）及当前包内worker子集3/3；新源码和静态两包独立0。低推理强度经同一模型能力proof及新SavedCodex指纹核验，GUI核对27/保存28与3次真实C工具模型往返成立。单任务预算默认8，可由本人明确保存1..24；会议当前24/工具10，历史5模型/4工具未重置。

累计setup28/30、固定3/3、共同模型19/35、工具12/35，飞书46产品入口/身份40/分页9，口径见本轮记录。私聊120k/累计模型12尚待答复，文档不自动重试。当前全局暂停、代理配置开启。C3-23等待页旧结果摘要正在最小修复；真实sleep/wake与最终公开记录审阅未完成，阶段目标保持active。
