# Vesivo

**连接你的数字世界。**

个人 AI 智能代理。首发 Apple Silicon / macOS 15+；第一阶段仅验证官方飞书 CLI 的本人账号消息接入。

当前工程与真实验收进度以 [验收证据](evidence/phase1/acceptance.json) 为准。真实账号必要项未通过前，本阶段不能宣告完成或合并 develop。

- [执行范围与分工](docs/phase1/plan.md)
- [已确定的产品决策](docs/phase1/product-decisions.md)
- [验证命令与授权流程](docs/phase1/runbook.md)
- [真实授权的审阅方案](docs/phase1/authorization-request.md)
- [第二阶段接口与交接](docs/phase1/handoff.md)
- [设计定稿](design/approved/README.md)

开发验证使用 Node 24 内置工具和 SQLite，无第三方运行依赖；最终用户无需准备 CLI 或开发环境，图形化连接与 CLI 管理由第二阶段实现。
