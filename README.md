# Vesivo

**连接你的数字世界。**

个人 AI 智能代理。首发 Apple Silicon / macOS 15+，采用 Tauri 2 原生客户端、Vue 界面及随包运行组件。第三阶段已实现本机任务、记忆、受托策略、持续调度、模型工具循环、接管与恢复，真实模型工具闭环和三个真实飞书场景仍待验收，阶段尚未完成。

当前真实结果与缺口见[2026-11-24记录](docs/phase3/real-preparation-20261124.md)：本人已将核对总上限提高到30次，现用20/30；固定测试3/3不变。d668固定推理曾通过；1bf2378包已实际启动、核对/保存并执行一次受控业务诊断，返回静态stream_shape，工具/发送均0。模型累计5/20（3固定＋2业务失败），私聊阈值40000内原20000和本轮20000未知用量均保留冻结，已全局暂停。官方取消收尾事件的确定合同缺口已修复，5c0b35a新包完成构建与独立静态复核，尚未启动或真实重验；不认定该缺陷是实际唯一根因。三场景未通过，七项平台补权仍延期。

第三阶段构建与使用见[开发说明](docs/phase3/development.md)，范围见[真实验收计划](docs/phase3/real-acceptance-plan.md)。较早切片另留[本机 Codex 交接](docs/phase3/local-codex-handoff.md)、[前七次Codex核对记录](docs/phase3/codex-limited-acceptance.md)和[API历史交接](docs/phase3/handoff.md)，其次数与摘要只代表各自截点。当前仍在功能分支，未合develop/main、未推送或发布。

已实现[本机 Codex 订阅接入](docs/phase3/adr-002-local-codex.md)，保留原API模式。用户可检测兼容的既有Codex、明确核对ChatGPT登录并选择模型，无需填写API Key；必要上下文仍发送到其服务。当前仅支持已审阅的固定官方安装/版本。真实固定推理已通过，两次真实业务工具链尝试被协议校验拒绝；尚不能保证动态工具业务或任意安装均可用。

第二阶段历史构建说明见[开发说明](docs/phase2/development.md)，运行边界见[运行架构](docs/phase2/adr-001-runtime.md)，产物、实现与阶段边界见[第二阶段交接](docs/phase2/final-handoff.md)。原阶段结果与条件性缺口分别见[验收记录](docs/phase2/acceptance.md)和[验收总表](evidence/phase2/acceptance.json)，保持原样；其历史许可不延续到第三阶段。

第一阶段真实接入28/28、原阶段工程90/90及独立审查通过；R15修复后离线基线为91/91，详见[一期最终交接](docs/phase1/final-handoff.md)及[完成后复核](docs/phase1/post-completion-review.md)。一期许可均已结束，本轮真实动作另获许可并独立计数。

- [执行范围与分工](docs/phase1/plan.md)
- [一期新目标、当时权限与只读状态](docs/phase1/current-status-20261123.md)
- [已确定的产品决策](docs/phase1/product-decisions.md)
- [验证命令与授权流程](docs/phase1/runbook.md)
- [真实授权的审阅方案](docs/phase1/authorization-request.md)
- [飞书开通、鉴权实录与客户端引导材料](docs/phase1/onboarding-materials.md)
- [一期对客户端阶段的交接](docs/phase1/handoff.md)
- [设计定稿](design/approved/README.md)

最终 `.app` 自带固定 Node 24.18.0、飞书 CLI 1.0.100、产品 worker 和前端资产，不依赖用户的 Node、飞书CLI、npm、源码目录或 Vite。可选本机Codex模式使用已经安装且兼容的官方Codex。签名、公证与面向普通用户的分发验证属于第四阶段。
