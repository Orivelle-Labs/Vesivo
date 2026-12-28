# 青雀（Vesivo）文档

[项目首页](../README.md) · [下载 macOS 正式版](https://github.com/Orivelle-Labs/Vesivo/releases/latest) · [完整使用指南](phase4/user/guide.md)

## 日常使用

| 要做的事 | 操作入口 |
| --- | --- |
| 首次使用 | [安装](phase4/user/guide.md#安装) · [连接飞书](phase4/user/guide.md#第一次连接飞书) · [选择模型](phase4/user/guide.md#选择模型) |
| 管理收信和回复 | [会话范围](phase4/user/guide.md#收信与会话范围) · [重点关注](phase4/user/guide.md#重点关注) · [起草与发送](phase4/user/guide.md#起草与发送) · [表情回应](phase4/user/guide.md#表情回应) · [接管与暂停](phase4/user/guide.md#接管与暂停) |
| 结合资料回复 | [看图回复](phase4/user/guide.md#看图回复) · [自动阅读云文档](phase4/user/guide.md#自动阅读云文档) · [指定资料](phase4/user/guide.md#指定资料与安排日程) |
| 跟进事项 | [本机待办与完成依据](phase4/user/guide.md#本机待办) · [委托任务与日历](phase4/user/guide.md#指定资料与安排日程) · [核对用量和结果](phase4/user/guide.md#用量与结果核对) |
| 管理记忆 | [会话总结](phase4/user/guide.md#在会话里立即总结) · [回复学习](phase4/user/guide.md#回复学习与记忆管理) · [确认与引用](phase4/user/guide.md#确认与管理记忆) · [整理已确认记忆](phase4/user/guide.md#整理建议与安排学习) |
| 解决连接或运行问题 | [重新连接飞书](phase4/user/guide.md#恢复飞书连接) · [诊断日志](phase4/user/guide.md#组件与诊断) · [按现象排障](operations/diagnostics.md#按现象定位) |
| 升级与管理数据 | [应用内更新](phase4/user/guide.md#应用内更新) · [手动备份](phase4/user/guide.md#手动升级与备份) · [升级失败](phase4/user/guide.md#升级失败与恢复) · [清理数据](phase4/user/guide.md#数据卸载与清除) |

macOS 安装包内的 `Vesivo.app/Contents/Resources/Vesivo-Guide.md` 可离线查阅。各版功能以对应发行说明和随包指南为准。

## 开发与维护

| 主题 | 文档 |
| --- | --- |
| 组件、数据与权限 | [运行架构](architecture/runtime.md) · [飞书接入](architecture/feishu.md) · [模型与凭据](architecture/models-and-credentials.md) |
| 代理执行 | [回复、任务与记忆](architecture/agent.md) · [会话待办识别](architecture/agent.md#会话待办识别) · [群动态分析](architecture/agent.md#重点关注) · [云文档读取](architecture/agent.md#来信云文档) |
| 构建与检查 | [本地开发与 macOS 发布](development/build-and-release.md) · [验证指南](testing/validation.md) · [飞书 CLI 运维](phase1/runbook.md) |
| Windows x64 工程验收 | [测试包与安装](development/windows.md) · [飞书专用账户](architecture/feishu.md#windows-专用账户) · [自动验收与实机清单](testing/windows.md) |
| 跨版本兼容 | [Rust 升级演练](testing/rust-transition.md) · [业务与测试对应表](testing/rust-baseline.md) · [1.1.0 与 1.2.0 工程验收](testing/rust-acceptance.md) |
