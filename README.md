# Vesivo

**连接你的数字世界。**

第四阶段正在收尾，**首发尚未完成**。按本人决定采用 Vesivo 专用自签名证书，Apple 公证和 macOS15 实测已移出本轮要求，最低系统声明仍为15.0。build23 的[原生 API 工具闭环](docs/phase4/build23-api-tool-loop-result.md)已通过：两轮真实推理、一次记忆检索，完整用量共 3,683 tokens。本机单实例、[菜单栏恢复](docs/phase4/build23-menu-restore-result.md)、保留0.3合成数据到当前版本的非凭据升级及重复启动也已通过。隔离 Codex、当前凭据升级往返、干净用户首次使用、无可用 Codex 程序的真实 API 环境及完整生命周期仍有缺口；睡眠／唤醒按本人指示保留缺口。全部本轮实例已退出，API 许可撤销，累计保守 16/18，阈值余 22,364，旧未知冻结 135,166 保留。没有公开发布或 main 收口。

最新结果见[原生 API 验证](docs/phase4/build23-api-tool-loop-result.md)、[第四阶段工程收口与缺口](docs/phase4/closeout.md)、[验收总表](evidence/phase4/acceptance.json)。普通用户说明见[使用与恢复](docs/phase4/user/guide.md)，构建和实际发行步骤见[第四阶段开发说明](docs/phase4/development.md)。下文保留第三阶段及更早交接，其“当前包/当前结果”只属于各自历史截点，不覆盖第四阶段工程来源，也不延续旧真实许可。

个人 AI 智能代理。首发 Apple Silicon / macOS 15+，采用 Tauri 2 原生客户端、Vue界面及随包运行组件。第三阶段已实现任务、记忆、受托策略、持续调度、模型工具循环、接管与恢复；第三阶段已完成并显式合并develop。三个真实业务场景通过，真实睡眠唤醒经本人明确调整为非阻塞暂缓项，仍未运行。

当前结果见[2026-11-24记录](docs/phase3/real-preparation-20261124.md)：原私聊跟进一次后依据真实回执完成；唯一授权文档正文交回模型后，原私聊有来源回复已严格回查；原群实际选时后，唯一会议、既定邀请及结果消息均已核验，A/C由本人GUI确认收尾。会议为11月25日19:00–19:30 Asia/Shanghai，邀请仍待对方回应。最终应用全局暂停、代理关闭，63418未知用量冻结保留。

本机Codex接入使用兼容的既有ChatGPT登录并选择模型，无需API Key；保留原API模式，必要上下文仍会发送到所选服务。当前仅支持已审阅的固定官方安装/版本，已真实验证动态工具、平台结果回模型及三场景；兼容边界见[ADR](docs/phase3/adr-002-local-codex.md)。当前包来源7640951，Node540/540，Rust80通过/1原忽略（同源码历史来源），包内worker子集3/3不累加。

构建使用见[开发说明](docs/phase3/development.md)，授权与消耗见[真实验收计划](docs/phase3/real-acceptance-plan.md)，产物及剩余项见[当前交接](docs/phase3/local-codex-handoff.md)。历史切片[前七次Codex记录](docs/phase3/codex-limited-acceptance.md)和[API历史交接](docs/phase3/handoff.md)只代表各自截点。最终完成条件及实际合并见[逐项审计](docs/phase3/completion-audit.md)；实现no-ff合并SHA为`3205b1484812e51b7743d35ccb6ad70b0d56577b`，未合main、推送或发布。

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
