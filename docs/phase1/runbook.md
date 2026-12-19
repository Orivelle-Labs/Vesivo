# CLI 开发与运维

普通用户通过[使用指南](../phase4/user/guide.md)操作客户端；本页面向需要核对低层接口的开发者。命令从仓库根执行，入口为 [tools/phase1.mjs](../../tools/phase1.mjs)。

无参数运行只显示帮助：

```sh
node tools/phase1.mjs
```

`verify` 核对锁定来源与设计清单，不等价真实飞书接入。`init-private` 准备项目私有配置；`identify`、`discover`、`history`、`poll`、`status` 及发送相关命令具有不同实际影响。使用当次明确的私有 profile 和操作 ID，先检查工具帮助、资格和目标，不继承旧文档的次数、对象或业务写入许可。

发送先计划及 dry-run，实际执行仍需明确操作授权和持久 UUID；unknown 只核对原操作，不重复发送。不同开发工具的 profile 不能当作桌面独立连接已成立的证据。配置和凭据不得写入文档、命令输出或 Git。

CLI 来源由 [cli-lock.json](../../config/cli-lock.json)维护，设计约束见[设计规范](../development/design.md)。本页保留既有帮助入口路径，已结束的验收命令、临时对象和历史额度均不作为现行操作步骤。
