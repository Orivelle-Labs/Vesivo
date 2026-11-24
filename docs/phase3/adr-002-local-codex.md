# ADR 004 — 本机 Codex 订阅接入

当前执行状态见[最终交接](local-codex-handoff.md)与[完成审计](completion-audit.md)。本文件中的“尚未获许可/未真实验证/下一构建”等为各条设计或研究写作时的历史状态，不能覆盖最终实测来源；本人最新将实际sleep/wake设为非阻塞暂缓项，不改变本文件运行时保护契约。最终集成分支为feature/vesivo-task-budget-control。

状态：API/本机Codex工程已实现，固定推理、真实工具往返和回执场景已通过；文档实际正文已读但回复未完成，会议及真实sleep/wake仍在验收。当前许可setup总30、固定推理3（均按累计使用）、共同模型和工具各35；七项飞书补权已生效。实际产物、消耗和缺口以[2026-11-24记录](real-preparation-20261124.md)首节为准，不由历史工程截点替代。

## 路线与范围

使用已经安装的官方原生 Codex 的 App Server stdio 接口，由 Rust 管理专属子进程。首个兼容目标是本机检测到的 `0.171.0-alpha.13`，官方源码标签 `rust-v0.171.0-alpha.13` 对应 `581161ab41e643d942e1e1b5f561034060bf18e3`。不安装或升级宿主软件，不改默认 Codex 配置，不复制或解包登录 token，不接入用户正在使用的 Codex chat，不改变 HOME/CODEX_HOME。Codex 自身使用既有 ChatGPT 登录；API key 登录不能冒充订阅模式。必要内容仍发到 Codex 连接的服务，本机接入不代表离线推理，订阅额度和模型可用性由服务决定。

官方参考：[App Server](https://developers.openai.com/codex/app-server/)、[配置](https://developers.openai.com/codex/config-reference/)、[锁定源码](https://github.com/openai/codex/tree/581161ab41e643d942e1e1b5f561034060bf18e3)。动态工具是实验接口，兼容性不靠版本号猜测；配置或协议无法满足必要约束时拒绝启用，不能降级为通用 `codex exec`、shell 或提示词约束。

## 统一模型与工具边界

`shared/ipc.ts` 中 ModelConfig 为 `openai-chat-completions` / `codex-app-server` 联合。公共 `ready` 表示原生已完成本模式所需核对；Codex 无 API key 字段。内部 `native.modelChanged` 传无凭据的 `{fingerprint,ready,protocol,hardOutputTokenLimit,requiresReportedUsage}`，旧 API fixtures 的 `keyConfigured` 仅作兼容。任务模型请求/响应结构和10个 Vesivo 白名单工具不变。

每次 `complete` 使用独立 ephemeral thread/turn，输入只包含当前请求的必要 transcript，不恢复历史 Codex 会话。只接受本轮提供的第一个真实 dynamic tool call，不回复工具结果。锁定版普通 TokenCount 在等待工具结果后才通知，但 private `rawResponse/completed` 会先提供同 thread/turn/response 的单次真实 usage：原生仅消费该精确usage和响应计数、有界丢弃其他rawitems，不打印/转发/落盘reasoning；收到唯一完成响应后 interrupt 并回收专属进程，确认停止才交给 Vesivo 执行计划。若无完整usage、多响应或不匹配则按未知/不兼容停下，不放行工具。不给 Codex 该工具的执行结果来继续内部代理循环；真实工具由现有运行时执行并记账，下一 complete 才携带真实结果。最终文本也须等 turn 正常结束并回收。拒绝未知工具、审批/权限请求、不匹配 thread/turn/call、超大/重复/迟到结果；不执行原始 stderr 或模型文字。

启动前固定禁用 hook、通知命令、插件/apps、MCP、shell、文件读写、浏览器、web、代码执行、多代理、独立 memory/skills 和未经本人核对的本机上下文。以空项目内 cwd、ephemeral、明确 base/developer instructions、禁项目 instruction-file 读取及受管模型目录实现。锁定版全局 AGENTS.override.md/AGENTS.md 不受 project_doc_max_bytes 控制；这些已知配置文件须在 inspect 返回路径/摘要，由本人明确接受后才可作为接入配置影响推理，不能作为工具或策略授权。保存/推理绑定这些来源摘要，变化使接入失效；不把正文返回 renderer 或写日志。此项取代最初方案不可实现的“零全局指令”假设，不隐瞒 Codex 现有配置影响。`.env` 或无法安全限制的受管/未知执行配置暂拒绝，不自动改文件。必须核对锁定版实际配置与工具注册路径；受管 catalog 要移除 apply_patch、shell、额外 experimental tools 和继承的模型指令。仅 `read-only` sandbox 或仅断掉动态工具回复均不构成上述隔离。不能等外部工具已启动后才禁用。无法证明的安装/配置应返回 unsupported，保持旧 API 可用。

程序检测只枚举已知安装位置并读取文件信息，GUI提交稳定 installationId，不接受 renderer 给任意路径/argv。明确点击核对才读取 Codex 必要配置和上述已知全局指令，并启动 Codex 允许其正常读取已有登录及必要续期；其正常别名临时目录/凭据刷新/元数据请求属于此次访问的可见影响，开发真实核对仍须本轮许可。原生保留短期 inspectionId 和已核对模型集合；保存不推理，只接受该核对结果中的模型。恢复应用后 Codex 就绪状态须重新核对，不能仅凭保存过路径就宣称可用。切换模式、模型、程序内容或登录主体变更使指纹改变/失效并取消旧计算，旧策略须重新审阅，已有用量不退款。

## 启动与隐式上下文

本地允许表现识别官方service_tier字符串及model_providers/marketplaces/desktop三张table；配置原值保留并全量绑定摘要。只用固定openai，拒绝built-in openai子表覆盖，未选provider不参与本轮工厂；marketplaces仍被plugins/discovery关闭门拦住；desktop在锁定stdio/config/thread链仅保留与投影，不成为执行/指令来源。未知表、非法类型和强制登录仍拒绝，原OS护栏不变。两次实际预检失败及固定源码独立核对见[有限验收记录](codex-limited-acceptance.md)，不能把新允许表当作真实服务已兼容。

固定版以CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED=1子进程环境标记关闭本次remote control，不支持同名CLI旗标；不改变持久宿主配置。自有model_instructions_file和experimental_compact_prompt_file必须trim后非空，使用固定Vesivo约束正文；合法空instructions/developer_instructions覆盖保留。

第7次后的固定源码审查发现：stdio在RPC前初始化SQLite并可能扫描真实sessions作backfill。原写入/进程profile没有覆盖这一读取；既有入口是否走到该阶段未知，不把“没有thread/turn”说成“没有历史读取”。da62e66已以v3 OS profile禁止历史roots/files/DB族读取，预检仅元数据拒绝别名/硬链；官方把不可读sessions视为无可读rollout，在owned DB正常完成空backfill。没有重新指向HOME或手写Complete。启动前会消费的environments.toml任何存在即拒绝，OS同时阻止后添文件/符号链接；不读其正文或连接远程环境。新macOS合成例已证明这些隔离，真实服务兼容仍待解锁后核对。

固定版在stdio前强制解析`installation_id`，即使有效也以read+write+create打开。v4仅复用已有普通文件：当前owner、非符号/硬链、0644、长度受限且UUID可解析；缺失或异常即unsupported，不创建、修复或改权限。原生以只读O_NOFOLLOW/CLOEXEC文件描述符持共享锁，核对dev/ino、元数据与内容摘要，绑定配置指纹；每次spawn前及成功返回前复核。精确路径只允许必要写意图打开，OS显式拒绝create/mode/unlink；项目内实际OS例已证明现有打开成功、创建/改权限/删除/双向rename拒绝，其他历史/环境/fork/exec规则保持。合法UUID+0644符合固定SDK不写入的快路，共享锁阻止其exclusive修复；锁持续到child确认wait/reap且读写线程join，未确认回收则保留FD到原生退出，不阻止新guard取得另一份shared lock。advisory锁不能阻止其他同UID进程绕过锁重命名；前后校验用于发现变化，不宣称原子路径隔离或恶意并发下的绝对不变保证。

`config/read`会将ConfigToml投影为ApiConfig；ToolsV2仅含web_search，两个工具开关不会出现在typed tools里。仅当update_plan或experimental_request_user_input整个子项缺失、tools仍为对象且预期为false时，允许以唯一最高且有效的sessionFlags.raw中的严格false旁证，并要求完整叶键origins.name/version与同层精确一致。子项存在却畸形、值冲突、来源或层级异常，以及其他字段缺失，仍拒绝。该校验共用于inspect、verify与run，不从低层false猜测有效配置；实际第10次未留raw，修复这一源码缺陷不代表已排除所有真实配置差异。

f6c1358增加同一原生CodexRuntime的不可逆故障隔离：actual spawn、Child/lease与stop登记同门闩，任一回收/有界reader drain无法确认即隔离并取消同域在途。proof发布/消费、ready读写、verify/run及异步取回后的结果接受均在同门闩提交；重新核对/保存、清配置或新文件guard不能重置。管道I/O、wait/reap及join不持门闩，部分初始化失败由立即建立的RAII所有权收敛。正常取消且确认回收不误隔离；API模式及非活动API凭据保持。只有新原生运行期恢复，已经在隔离前提交的结果不追溯撤回，不承诺跨进程瞬时撤回。此故障只经项目合成注入验证，未制造真实SDK故障。

仅CLI feature=false不足以约束远程托管pin。先以官方`app-server --print-startup-config`读取启动要求（该路径不初始化environment/thread/plugins），任何非空受管约束即unsupported；实际stdio内再次核对requirements和effective config。两次远程取值不是原子快照，不能声称没有漂移窗口。锁定源码的插件后台更新会实际spawn Git并同步/安装/移除插件缓存，Git还可读取已有hooks/helper；为此所有自有Codex启动还需固定macOS子进程沙箱，禁止fork和初始Codex外的exec，并限制写入范围。该防线只施加到本次子进程，不改变系统设置；缺失/不支持时拒绝启用，不能放宽为shell。该层的实际fixture结果单列，不以CLI源码审查替代OS验证。

非空`selectedCapabilityRoots`会开启skills list/read，并非host技能过滤器，继续使用空列表。锁定版`skills.include_instructions=false`和`features.skill_search=false`组合使preparation直接提供空host catalog，关闭相关展示/工具；`skip_host_skill_discovery`单独不起作用。唯一Text输入的内层JSON将`$`、`@`、`/`等自动mention字符编码成字面Unicode转义，JSON解码须逐字还原原消息；不发送Skill/Mention输入项。由此不可信会话文本不能借`$skill`或插件链接加载其他本机正文。Codex正常配置元数据的内部处理仍属明确核对的接入过程，不能成为事务工具。

不人为设`forced_login_method`来改变现有登录。已有不兼容的强制登录/工作区配置保守拒绝，实际account/read前后必须为ChatGPT及同一主体；不调用logout/revoke。除拒绝本身外，不清除或重置其他接入的登录状态。

## 固定低推理强度规划（下一构建验收）

受控规划每轮只作一个动态工具决定。为使该用途的推理强度可核对，固定版本使用仅自有子进程的 `model_reasoning_effort="low"` 覆盖，并在 `turn/start` 显式给 `effort:"low"`，不改宿主默认配置、模型或登录。它有望降低延迟，不保证在时限内完成，也不解释此前实际停止的唯一原因。60秒、usage冻结、首工具截断、取消/fence和确认回收保持。

核对使用原有 `model/list` 返回的 `supportedReasoningEfforts[].reasoningEffort`，仅选定且明确支持low的同一模型可保存；缺失、畸形或不支持时静态拒绝，不换模型或回退默认。私有SavedCodex保存固定 `plannerEffort:"low"`，其完整序列化已参与指纹；旧记录可读但不能沿用旧就绪证明，须重新核对、接受既有指令来源并保存，依赖旧指纹的会话策略仍须本人重新审阅。公开IPC、sanitized模型目录和工具清单不增加旁路。

固定官方依据：[turn/start effort](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/app-server-protocol/src/protocol/v2/turn.rs#L280)、[模型支持度](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/app-server-protocol/src/protocol/v2/model.rs#L132)。B另逐件核对该字段经turn_processor进入Responses reasoning的消费链；不能把混合版本研究缓存当精确581依据。新的源码/fixture和实际新包验收分别记录，不以旧真实调用给新档位盖章。

## 预算口径

Codex 模式的 modelCalls 是 Vesivo 推理回合，不是上游 HTTP 次数。单任务累计回合默认8、本人可通过现有GUI/CAS明确设置1..24；与策略累计回合同时核验，跨等待、恢复和重启不重置。每次激活仍至多8回合，单任务16工具、策略累计工具/写入、单回合最多60秒、每次激活时长和输出字节界限继续生效；不提供工具执行结果让Codex内部展开后续回合，不自动重试整个任务。锁定版内置openai provider忽略配置中的request_max_retries/stream_max_retries覆盖，不能声称已关闭其内部重试；以本机时间/字节/响应数与实际usage/未知冻结限制该回合。

锁定 App Server 暂无已证实的单轮输出 token 硬上限。此模式 token 是按真实报告用量停止下一回合的阈值，单轮可能超过，不能写成2048硬限或金额硬限。开始时冻结当前策略剩余 token 额度（非实际 token 估计/上界），有完整 usage 后释放冻结并累计真实值；缺失/失败则保留冻结并在新增工具效果前进入 waiting_owner。本人提高阈值并重新审阅策略才能授予新的可用额度，旧未知记录保留。API模式保留已有输出限制与预留语义。UI说明差异，不伪造token0或费用。

## 最小完成条件和所有权

|角色|独占写入|新功能分支|
|---|---|---|
|主|shared/、src/client/、根配置/tools/docs/evidence、test/phase3/integration/|feature/vesivo-local-codex（总功能 worktree）|
|A|src/agent/、test/phase3/agent/：ready门槛/预算语义/未知用量停止|feature/vesivo-codex-runtime|
|B|src-tauri/：检测/核对/存储/官方协议/取消/回收/迁移及Rust测试；先关闭可行性疑点|feature/vesivo-codex-native|
|C|client/、test/phase3/ui/：现有模型卡内模式选择和真实状态/预算说明|feature/vesivo-codex-ui|

先离线验证协议、API迁移、首工具后无续跑、越界拒绝、模式/身份/二进制变化、取消退出、未知用量、工具结果下一轮回传；再生产构建、原生静态/GUI核对和独立审查。最终准备含本机 Codex 影响/额度的具体真实计划，未经本轮许可不启动实际登录服务或模型。真实订阅推理、真实飞书三个场景和既有原生缺口继续为必要项，不把替身升级为实际通过。

## 新增产品方法

- `model.codex.detect {}` → `{installations:CodexInstallation[]}`；仅本机文件检测，不启动程序或读取登录。
- `model.codex.inspect {installationId,confirmLocalAccess:true}` → CodexInspection；最多30秒，不发送任务/消息/资料，不推理。返回已知全局指令的 instructionSources 路径/摘要，不返回正文；短期 inspectionId 必须原生保存并绑定安装内容/登录主体/模型集合/指令摘要，过期拒绝保存。
- `model.saveCodex {inspectionId,model,acceptLocalInstructions:true}` → 当前 snapshot；保存单一活动接入模式，保留非活动 API key 的原生隔离。API保存照旧；删除模型配置移除 Vesivo 保存的所有模型设置/专用密钥，不注销 Codex 登录。
- `model.test {confirmCost:true}` 沿所保存模式发送一次固定最小文本；无联系人/消息/任务。Codex可能占订阅额度。测试成功只证明此固定请求，不冒称三个业务场景通过。

保留 schemaVersion2/phase3；这些为第三阶段未发布契约的增量扩展。所有方法仍走 requestId/CAS、暂停/清理/睡眠屏障与原生白名单，worker不获得本机 Codex执行能力。

独立源码核对：上述精确usage顺序来自锁定提交 core/session/turn.rs 的 record_observed_response_completed → drain_in_flight，以及 core/session/mod.rs 的 RawResponseCompleted 先于普通token累计；app-server/bespoke_event_handling.rs 映射相应带 threadId/turnId/responseId 的通知。A已独立核对同一源码，尚无实际服务验证。
