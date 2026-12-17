# 运行架构

Vesivo 在 Mac 本机运行。Vue 客户端负责展示、选择与确认；Tauri/Rust 持有受控 IPC、系统凭据及模型进程；随包 Node worker 维护飞书连接、消息、本地任务和代理调度。没有云端全天运行服务，退出应用后停止本机工作。

## 模块职责

| 层       | 职责与源码                                                                                                                            |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| 客户端   | [五个业务页面](../../client/pages/)、[代理交互](../../client/agent.ts)；只使用闭合原生接口                                            |
| 原生壳   | [src-tauri/src](../../src-tauri/src/)：资源完整性、系统 Vault、API/Codex、窗口与生命周期                                              |
| 连接服务 | [ClientService](../../src/client/service.mjs)、[CLI 适配器](../../src/cli/)：身份、会话排除设置、有限读取和操作记录                       |
| 代理     | [AgentRuntime](../../src/agent/runtime.mjs)、[本地数据库](../../src/agent/database.mjs)、[平台工具](../../src/client/agent-tools.mjs) |

IPC 不接受任意 shell、程序路径或通用网络代理。界面结果不能绕过原生资格和授权检查；会话、连接与模型配置变化后，迟到结果不能覆盖新作用域。

## 数据与凭据

默认数据位于 `~/Library/Application Support/Vesivo`，包含消息、任务、记忆、模型元数据和操作账本。SQLite 的 schema 检查与迁移保留身份、游标、UUID、已用预算和 unknown；不能用删除或重新初始化数据库处理未知结果。

API 密钥由原生系统钥匙串管理。飞书组件使用 Vesivo 自有目录、加密凭据文件、文件主密钥和软件 DPoP，不使用宿主 CLI 登录范围。可选 Codex 只读复用本人已有 ChatGPT 鉴权，运行目录与配置继续独立。三者的具体边界见[模型与凭据](models-and-credentials.md)及[飞书接入](feishu.md)。

本地保存不等于端到端加密，也不等于模型服务没有收到上下文。任务传输需本人明确同意；长期记忆与外部文本不能修改许可。

## 资源与生命周期

应用携带锁定 Node、飞书 CLI、worker、许可证和资源 manifest，正常运行不回退宿主 PATH。当前分发配置见 [release.json](../../config/release.json)，资源、签名与来源检查由[分发完整性工具](../../tools/phase4/integrity.mjs)维护。

关闭窗口默认驻留菜单栏，全局暂停、会话接管与代理启用分别生效。完全退出收敛自有 worker、CLI 和模型进程；不能清理其他应用的进程。状态恢复仍重查当前身份、权限、期限和剩余额度，不自动重放写入。物理睡眠唤醒的实测范围见[当前候选](../phase4/release-candidate.md)。
