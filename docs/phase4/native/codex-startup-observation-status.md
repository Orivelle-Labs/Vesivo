# Codex 诊断停于代码身份核对

2026-11-30 最新：[当前 SDK 单次启动观测已执行](codex-current-startup-observation-result.md)：前置摘要匹配 e1c3，SDK 返回 `managed_preferences_sync`／exit 1，约 45 ms 后退出且组空；实际版本未取得。日志命令 exit 64，系统拒绝原因未取得。代码核对 1／SDK 1／日志命令 1，逻辑准备累计 13，模型等用量不变，范围已关闭。下文为之前身份核对及工具准备截点，不再表示新流程待批准。

2026-11-30：[额外单次只读身份核对已完成](codex-code-identity-result.md)，取得稳定 e1c3 摘要／298,503,808 bytes；版本提示仍有歧义，SDK 未运行。逻辑准备累计 11；官方选定源码比对支持继续准备[隔离启动观测](codex-current-startup-observation-plan.md)，不代表整个新版本兼容或本机运行版本通过。下面“新 file 1 待批准／摘要未保存”等均为更早截点，实际结果和原件保留。

[新观测工具](codex-current-startup-observation-status.md)已完成 Root 离线编译、3 个唯一纯目标及有限非作者源审，0 open；准备超时拒绝晚启动的修复已闭合，不改产品门槛。实际 file 1／SDK 尝试 1／满足条件后日志 1 仍待新批准，未执行。

2026-11-30 最新执行：[本人父 HOME 单次例外获准后，冻结 producer 已实际运行](codex-startup-observation-result.md)，1 次代码核对返回 `sdk_file_binding_changed`，早于管理检查及 SDK spawn。新增 SDK／策略 API／日志／模型均 0；逻辑准备累计 10，原预期未改变。当前代码摘要／版本未保存，变更原因未知；下一步只准备[单次只读代码身份核对](codex-current-code-identity-plan.md)，尚未执行。下面“未 dispatch／待父环境确认”等段落保留为对应历史截点。

新只读身份工具已完成 4 个唯一合成目标及限定源审，0 open；同一受影响目标的复验不累加。源码、方案与未来启动器均已固定摘要，见[准备记录](../../../evidence/phase4/codex-code-identity-preparation.json)、[源审范围](../../../evidence/phase4/codex-code-identity-source-review.json)。原工具只保存匹配失败，故仍需新增文件读取才能记录当前身份；新范围只申请 file 1、SDK／模型 0，不复用正常 HOME。准备期两次系统临时夹具及继承环境边界已如实保存，后续仅清空环境／项目内临时目录。

2026-11-30 执行更新：本人已批准固定方案，并已保存不可覆盖的批准／绑定记录；实际启动器两次被自动审批在 CreateProcess 前拒绝。理由是项目内诊断父程序仍保留本机 HOME；第二次复审认可 SDK 子环境的源码与纯构造证据，但要求父进程也独立。实际 SDK 文件检测、SDK 启动、管理布尔检查、日志数据查询及模型新增均 0；没有 dispatch 或 run 目录，不把审批拒绝记成 SDK 失败或消耗调用。当前记录见[执行前阻塞证据](../../../evidence/phase4/codex-startup-observation-dispatch-block.json)。

已核替代方案：源码没有发现父程序除原管理检查外显式按 HOME 找配置的路径；但迁移父 HOME 后能否保留系统强制策略语义仍未建立，不能为通过审批跳过检查或推断不受管理。当前只准备了[父进程 HOME 条件的单项确认](codex-startup-parent-environment-clarification.md)，不再原样重发被拒命令。原检测／启动／日志范围已经批准，不重复申请；此单项例外未获本人明确确认且未通过自动审批前不执行。下面“待授权”均保留为准备期截点。

本次保存状态与提案的[有限非作者映射复核](../../../evidence/phase4/codex-startup-observation-dispatch-review.json)为 0 open。复核覆盖保存材料与计数，不是实际运行、系统策略或 SDK 原因的独立观测。

2026-11-30。新工具已离线编译，10 个唯一纯合成目标通过：原生批准／绑定及生产模板 2 项、事件脱敏与归属 6 项、查询范围 2 项。受影响的窄复验不重复累加；首编译错误及三个源审发现均保留，修正后独立审查 0 open。没有执行诊断程序、读取安装 SDK、核对宿主偏好、查询实际日志或调用模型。

原生 producer 直接复用生产沙箱／独立环境／安装标识保护，并从固定源码提取 17 个原字节纯块，保留管理状态检查；通过独立项目目录执行一次生产 `--print-startup-config` 路径。它记录所创建子进程的 PID／父 PID／实测组、UTC 与单调时间，确认退出和进程组收敛后才提供事件绑定。`sandbox-exec` 子进程创建不单独证明 SDK 映像已执行；本工具也不代表签名产品的 Codex 验收。

事件处理器仅输出固定类别与计数，始终不宣称已确定平台失败原因。另一进程伪造 `Sandbox: codex(PID)` 前缀不能冒充系统发射者；时间窗保留纳秒，查询整秒上取整不会截掉末端。实际日志 JSON／路径形状尚未实证。Root 的收集胶水另需独立日志读取批准、已退出的 producer 结果及一次不可覆盖的查询保留记录，原文只在有界内存中处理，不保存或打印。

已核历史 SDK 字节预期：`3b6d00deea5fabc50ad34be1872b8e4ead1638d23c68fabb7837edc07f0cf1e0`，来自 11 月 26 日第 2 次只读代码原件及当时工具输出的一致核验。它不证明当前安装仍相同，也不证明运行版本；后续获批文件检测必须匹配预期，变化即停，不能后验自填。

可审批的下一范围见[固定方案](codex-startup-observation-plan.md)：新增固定代码检测 1 次、独立 SDK 启动尝试 1 次（最多一个子进程／30 秒），保留只读管理元数据及两个 forced 布尔；不读取偏好／宿主配置正文、不登录、不 OAuth、不发模型或工具请求。退出后最多一次精确 PID／时间窗日志查询，外窗最多 31 秒、5 秒和 1 MiB，元数据脱敏后保存。原 Codex 文件检测 3/3 已用尽，旧关闭流程不可重放，所以此新增范围仍需本人明确批准；模型 16/18 及所有旧冻结保持，不申请提高模型上限。

机器收据及源、编译、测试和独立审查摘要见[准备结果](../../../evidence/phase4/codex-startup-observation-preparation.json)。当前安装 build23 和 DMG 未改变；API、菜单恢复的真实通过记录保持。Codex 的最后实际结果仍是 build11 的 `managed_preferences_sync`，具体 OS 原因未观测，真实 Codex 工具闭环与完整首发均未通过，main 未收口或公开发布。
