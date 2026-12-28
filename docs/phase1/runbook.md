# 飞书 CLI 开发与运维

[开发工具](../../tools/phase1.mjs)用独立配置核对飞书 CLI 和消息接口。客户端的登录状态、收信范围和会话许可与此工具分开。日常连接青雀见[首次连接飞书](../phase4/user/guide.md#第一次连接飞书)。

## 准备与检查

在仓库根目录运行 `node tools/phase1.mjs` 仅显示帮助。以下命令均接在脚本名后，默认读取本工作树的 `.local/profile.json`，可用 `--profile` 指定 `.local/` 内的其他配置。

1. `init-private` 创建尚未授权的配置，拒绝覆盖已有文件。核对其中的 CLI、配置目录和状态库路径。默认 CLI 为 `.local/cli/lark-cli`，初始化不会安装它。
2. 准备与[锁文件](../../config/cli-lock.json)一致的 CLI 后运行 `verify`。预期通过二进制摘要、本机版本和[设计文件](../../design/approved/ink-blue/manifest.json)校验，不进行账号认证。
3. 真实读取前确认当次许可覆盖本人身份、钥匙串写入和凭据刷新。使用 `identify` 核对租户、应用、本人和配置实例，确认 `.local/identified-binding.json` 后再将绑定写入私有配置。更换身份时另建配置和状态库，重新取得许可。

## 选择操作

| 命令 | 影响与条件 |
| --- | --- |
| `discover` | 需额外的会话发现许可。分页读取私聊和群聊目录，写入 `.local/discovery.json`。 |
| `status` | 会先实际核对本人身份，再展示本地会话计数和操作状态。 |
| `history`、`poll` | 按许可读取选定会话并更新本机状态。前者一轮，后者用 `--cycles` 和 `--interval-ms` 控制轮数、间隔，默认 6 轮、间隔 10 秒。 |
| `send-plan`、`send-dry-run` | 生成带固定操作 ID 的本地计划，拒绝覆盖已有计划。预演用模拟父消息标识，不派发真实消息。 |
| `send-execute`、`reconcile` | 均需指定 `--operation <id>` 和有效的计划批准。前者派发一个已批准操作并核对，后者只核对该操作。 |

历史读取和计划核对使用 `.local/selection.json`，从同一账号的发现结果中选择一名已核验的私聊用户和一个普通群。明确限定会话、历史起点、轮数、最短间隔和每轮容量。该范围只适用于此工具。

发送前逐项确认 `.local/send-plan.json` 的目标、正文、父消息及摘要。执行时重新核对 `.local/send-approval.json` 中的批准、摘要与有效期。回复只能指向同一计划中已核验的原消息。结果为 `unknown` 时保留原操作 UUID，先核对原记录。回读相符无法证明对方已读。

私有配置、正文、标识、密钥和登录材料留在受保护的本机目录。计划输出包含正文，不要复制到公开日志或 Git。
