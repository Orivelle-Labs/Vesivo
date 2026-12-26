# 青雀（Vesivo）文档

[项目首页](../README.md) · [下载正式版](https://github.com/Orivelle-Labs/Vesivo/releases/latest)

## 使用青雀

| 需要做什么 | 相关说明 |
| --- | --- |
| 安装并连接账号 | [安装](phase4/user/guide.md#安装) · [连接飞书](phase4/user/guide.md#第一次连接飞书) · [选择模型](phase4/user/guide.md#选择模型) |
| 决定读哪些消息、何时回复 | [收信范围](phase4/user/guide.md#收信与会话范围) · [重点关注](phase4/user/guide.md#重点关注) · [起草与发送](phase4/user/guide.md#起草与发送) · [接管与暂停](phase4/user/guide.md#接管与暂停) |
| 跟进事项与积累经验 | [资料、任务和日历](phase4/user/guide.md#资料任务与日历) · [核对执行结果](phase4/user/guide.md#用量与结果核对) · [记忆与学习](phase4/user/guide.md#记忆与学习) |
| 处理连接和版本问题 | [重新连接飞书](phase4/user/guide.md#恢复飞书连接) · [更新](phase4/user/guide.md#应用内更新) · [手动备份](phase4/user/guide.md#手动升级与备份) · [升级失败](phase4/user/guide.md#升级失败与恢复) · [清理数据](phase4/user/guide.md#数据卸载与清除) |

[完整指南](phase4/user/guide.md)随应用提供，离线时可在 `Vesivo.app/Contents/Resources/Vesivo-Guide.md` 查阅。各版可用功能以对应发行说明和随包指南为准。

## 技术参考

| 主题 | 文档 |
| --- | --- |
| 组件职责与本机数据 | [运行架构](architecture/runtime.md) · [飞书接入与权限](architecture/feishu.md) · [模型与凭据](architecture/models-and-credentials.md) |
| 回复、任务执行和学习 | [代理、任务与记忆](architecture/agent.md) |
| 本地运行与维护 | [开发与发布](development/build-and-release.md) · [故障诊断](operations/diagnostics.md) · [验证指南](testing/validation.md) |
| Windows x64 工程验证 | [构建和安装](development/windows.md) · [自动验收与实机清单](testing/windows.md) · [飞书专用账户](architecture/feishu.md#windows-专用账户) |
| Rust 版与升级 | [1.2.0 构建、升级与回退](testing/rust-transition.md) · [1.2.0 工程验收](testing/rust-1.2.0.md) |
| 1.1.0 过渡版 | [业务对应表](testing/rust-baseline.md) · [独立验收结果](testing/rust-acceptance.md#第二轮独立复核) |
