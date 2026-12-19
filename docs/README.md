# Vesivo 文档

[项目首页](../README.md)介绍产品，下面按使用和维护任务查阅现行说明。

| 任务                                 | 入口                                                 |
| ------------------------------------ | ---------------------------------------------------- |
| 安装、连接飞书、选择模型、委托与恢复 | [使用与恢复](phase4/user/guide.md)                   |
| 理解进程、本地数据和安全职责         | [运行架构](architecture/runtime.md)                  |
| 维护飞书连接、权限和资料接口         | [飞书接入](architecture/feishu.md)                   |
| 理解任务、记忆、预算和结果核对       | [代理与任务](architecture/agent.md)                  |
| 配置 API、Codex 与凭据生命周期       | [模型与凭据](architecture/models-and-credentials.md) |
| 开发、构建、签名和封装               | [开发与发布](development/build-and-release.md)       |
| 查看设计约束与独立预览               | [设计规范](development/design.md)                    |
| 选择必要检查、区分合成与实机结果     | [验证指南](testing/validation.md)                    |
| 核对当前候选和分发状态               | [候选与已验证范围](phase4/release-candidate.md)      |
| 排查本机认证、模型和运行错误         | [诊断方法](operations/diagnostics.md)                |
| 使用低层 CLI 开发工具                | [CLI 运维](phase1/runbook.md)                        |

## 维护原则

README 面向产品展示，短小且有助于使用的步骤可直接保留；详细说明按主题维护。有用内容留下并修正，重复内容合并，失效内容清理，不用旧稿归档或 Git 查询替代整理。软件内嵌指令与许可证属于运行资源；原始验收数据保留实际来源和结果，不改写为当前版本通过。

随包指南保留打包器所用路径和原字节；历史门禁所需的少量阶段依据、固定诊断输入及机器回执见[验证指南](testing/validation.md#门禁输入与原始回执)。这些输入不延续当时的真实操作授权。
