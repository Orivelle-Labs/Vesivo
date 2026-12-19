# 青雀（Vesivo）文档

[项目首页](../README.md)介绍青雀能做什么。软件界面、安装文件和本机目录沿用 Vesivo，下面的步骤与应用内名称一致。

## 使用青雀

[使用与恢复](phase4/user/guide.md)也是安装包内的离线指南。可以按当前要办的事直接查阅。

| 我想做什么 | 从这里开始 |
| --- | --- |
| 第一次安装和授权 | [核对安装包](phase4/user/guide.md#安装) · [连接飞书](phase4/user/guide.md#第一次连接飞书) · [选择模型](phase4/user/guide.md#选择模型) |
| 决定读哪些消息、谁来发送 | [收信和排除会话](phase4/user/guide.md#收信与会话范围) · [起草和发送](phase4/user/guide.md#起草与发送) · [接管和暂停](phase4/user/guide.md#接管与暂停) |
| 跟进承诺或安排会议 | [资料、任务和日历](phase4/user/guide.md#资料任务与日历) · [核对已有结果](phase4/user/guide.md#用量与结果核对) |
| 让回复更符合自己的习惯 | [记忆与学习](phase4/user/guide.md#记忆与学习) |
| 换版本或清理本机数据 | [升级与备份](phase4/user/guide.md#手动升级与备份) · [恢复旧版](phase4/user/guide.md#升级失败与恢复) · [清除与卸载](phase4/user/guide.md#数据卸载与清除) |
| 登录中断或运行异常 | [恢复飞书连接](phase4/user/guide.md#恢复飞书连接) · [收集诊断信息](phase4/user/guide.md#组件与诊断) |

## 开发与维护

- [运行架构](architecture/runtime.md)介绍桌面端、原生壳与本地工作进程的职责，以及数据和凭据存放位置。
- [飞书接入](architecture/feishu.md)解释身份、动态、增量收信和工具权限。[模型与凭据](architecture/models-and-credentials.md)说明 API Key、ChatGPT 登录和按功能选模。
- [代理、任务与记忆](architecture/agent.md)说明回复如何获准、任务怎样恢复、学习记录何时能用于起草。
- [品牌与界面](development/design.md)收录中文名、标志和预览。[开发与发布](development/build-and-release.md)说明本地运行、版本、构建和分发。
- [诊断方法](operations/diagnostics.md)按症状定位问题。[飞书 CLI 运维](phase1/runbook.md)列出低层检查会访问的资源。

## 验证与历史依据

先按[验证指南](testing/validation.md)选择与变更相关的检查。需要追溯旧结果时，查阅[阶段记录与原始回执](testing/validation.md#阶段记录与原始回执)或 [1.0.0 build27 的分发范围](phase4/release-candidate.md)。各项结论只适用于记录中的版本、环境和操作。
