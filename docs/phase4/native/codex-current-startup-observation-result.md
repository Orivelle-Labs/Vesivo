# 当前 SDK 启动失败，系统拒绝原因尚未取得

2026-11-30 14:12:40（本地）。已按本人对[冻结方案](codex-current-startup-observation-plan.md)的新增批准，执行一次固定代码前置核对和一次 SDK 启动。前置摘要与 e1c3 预期相等；子进程在原生产独立环境／沙箱中返回 `managed_preferences_sync`，exit 1，约 45 ms 后确认退出、自有进程组为空。没有产生 installation ID，实际版本仍为 `not_observed`，不将此前嵌入的 0.171.0-alpha.13.2 提示当作运行版本。

确认退出及绑定后执行的唯一日志查询返回 exit 64，stdout 0 bytes、stderr 89 bytes；原文按方案未保存，没有得到任何可判读的系统拒绝记录。因此本轮只证明当前独立启动仍失败于管理偏好同步，不能确定被拒绝的系统资源、具体平台操作或日志命令失败原因，不把“未取到记录”写成“没有拒绝”。完整受限材料与归属见[实际结果](../../../evidence/phase4/codex-current-startup-observation-result.json)。

随后只检查本机手册和 `log help predicates` 的静态帮助，没有再次查询日志。手册支持所用选项与日期格式，沙箱外内置帮助列明 `processIdentifier`／`composedMessage` 为有效字段；未确认命令参数缺陷。工具沙箱内帮助曾被拒绝，原件保留，不能将这次帮助错误倒推为此前查询的原因。见[命令检查及 Root 帮助补充](../../../evidence/phase4/codex-current-log-command-review.json)，其中 A 的手册检查与 Root 的帮助调用分别归属。

Root 准备批准文件前曾发现外层 Node 的项目 HOME 目录不存在，检查在创建批准／run 及 SDK 核对前停止，真实次数均 0；随后只创建项目专用 operator-home／operator-tmp，原冻结工具和源未改，首次失败保留。实际流程 SDK 核对 1、SDK 子进程 1、日志命令 1，单次范围已用完并关闭，没有重启或二次查询。

逻辑 Codex 准备 11→13，模型仍 16/18、已报 6,310、旧未知冻结 135,166、停止阈值 163,840／余 22,364；飞书 22/28、身份 39/40 保持。新增模型、登录、OAuth、飞书、钥匙串指令、外部业务写入、Vesivo 启动和安装均 0。父程序只按本次条件临时引用正常 HOME 做管理元数据检查；SDK 仍使用独立目录，宿主配置未改。SDK 内部网络及系统框架内部 I/O 未完全仪表化。

非作者 B 对 10 份指定保存执行记录及公共结果／计数映射做有限复核，0 open，未重跑真实动作、测试或重读安装 SDK；见[复核结果](../../../evidence/phase4/codex-current-startup-observation-result-review.json)。原始结果的 pending 字段保留其投影时点，当前总表已绑定完成后的复核；Root 后加的静态帮助另有明确归属，不扩大 B 的审查范围。

这是独立 Native 诊断，不是已安装 build23 的 Codex 产品验收。产品精确版本门槛仍为 0.171.0-alpha.13；真实 Codex 工具闭环、其余首发缺口、最终整体复核及 main 收口仍未完成。
