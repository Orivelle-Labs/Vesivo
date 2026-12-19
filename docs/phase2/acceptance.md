# 二期验收 · 桌面客户端

[二期验收总表](../../evidence/phase2/acceptance.json)记录 17 项通过、3 项未运行。该轮实测覆盖已有账号恢复、会话发现、原生凭据和客户端生命周期。下面列出当时未运行的三项检查及各自的适用条件。

## 真实远程模型

<!-- scope-model-remote -->

原验收目标第 7.6 条要求分开记录远程服务和本地替身。本人选择保留真实端点验证缺口，`model.realEndpoint` 为 `not_run`，远程计费请求为 0。[本机模型记录](../../evidence/phase2/model-session.json)覆盖受控服务的协议请求和系统钥匙串的保存、修改、重启复用、删除与密钥不回显。

## 真实消息窗口

<!-- scope-message-observation -->

原验收目标第 7.5 条规定，读取历史消息和观察新消息需要新的有限读取许可。当时只允许既有身份核对最多 4 次、会话发现每类最多 10 页。消息 API 调用为 0，`reading.realBounded` 为 `not_run`。选择、到期、撤销、累计计数和重启边界由真实 ClientService 配合离线替身验证。[飞书会话记录](../../evidence/phase2/feishu-session.json)单独记录身份和目录请求。

## 新用户和组织开通

<!-- scope-first-user -->

原验收目标第 7.4 条区分恢复既有连接与首次开通。当时没有创建新应用配置，首次开通调用为 0，`connection.firstUse` 为 `not_run`。既有账号恢复的结果仅适用于该账号和组织，首次授权、其他组织及跨租户路径仍待各自验证。

[独立审查](review.md) · [完成后的补充复核](post-completion-review.md) · [验证指南](../testing/validation.md)
