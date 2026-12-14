# Vesivo

**连接你的数字世界。**

个人 AI 智能代理。首发 Apple Silicon / macOS 15+，采用 Tauri 2 原生客户端、Vue 界面及随包运行组件。第二阶段提供图形连接、会话与动作许可、有限只读、用户自配模型、本机数据管理和菜单栏常驻；自主执行、任务与长期记忆留在第三阶段。

客户端构建与使用见[开发说明](docs/phase2/development.md)，运行边界见[运行架构](docs/phase2/adr-001-runtime.md)，产物、实现与阶段边界见[第二阶段交接](docs/phase2/final-handoff.md)。实际结果与条件性缺口分别见[验收记录](docs/phase2/acceptance.md)和[验收总表](evidence/phase2/acceptance.json)；不把本机模型替身写成真实远程模型通过，也不把既有本人授权恢复写成全新用户开通。

第一阶段真实接入28/28、原阶段工程90/90及独立审查通过；R15修复后离线基线为91/91，详见[一期最终交接](docs/phase1/final-handoff.md)及[完成后复核](docs/phase1/post-completion-review.md)。一期许可均已结束，本轮真实动作另获许可并独立计数。

- [执行范围与分工](docs/phase1/plan.md)
- [一期新目标、当时权限与只读状态](docs/phase1/current-status-20261123.md)
- [已确定的产品决策](docs/phase1/product-decisions.md)
- [验证命令与授权流程](docs/phase1/runbook.md)
- [真实授权的审阅方案](docs/phase1/authorization-request.md)
- [飞书开通、鉴权实录与客户端引导材料](docs/phase1/onboarding-materials.md)
- [一期对客户端阶段的交接](docs/phase1/handoff.md)
- [设计定稿](design/approved/README.md)

最终 `.app` 自带固定 Node 24.18.0、飞书 CLI 1.0.100、产品 worker 和前端资产，不依赖用户的 Node、CLI、npm、源码目录或 Vite。签名、公证与面向普通用户的分发验证属于第四阶段。
