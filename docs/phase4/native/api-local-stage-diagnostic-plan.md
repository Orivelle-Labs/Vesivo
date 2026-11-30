# API 取消阶段诊断方案

执行结果：[源码修复和离线验证已完成](api-local-stage-diagnostic-status.md)，尚未打包或安装。诊断为尽力保留，成功清理、注册前拒绝或通道关闭等情况可缺失；缺少诊断不能解释为没有 HTTP。以下保留实施前方案。

2026-11-28。build22 首回合在本人暂时无法处理系统授权时主动收尾，只有中断和未知用量记录，不能区分凭据读取与 HTTP 等待，也不能证明 HTTP 已发送或未发送。当前签名 build22 和封存 DMG 保持原样。

本次仅在功能分支实现本机诊断并作合成离线验证，不启动产品、读取真实凭据、运行 Codex、发起真实网络或安装新包。Root 先审方案，A 实现 Rust，B 实现 Node，交叉审查后显式合入本地 develop。

## 最小变更

- Native 每个 API 调用追踪实际到达的固定阶段，沿现有私有 `nativeModelReply` 增加可选 `apiLocalDiagnostic`。对象只有 `stage`、`termination`，不记录值、路径、正文、密钥或新增标识。
- `stage` 闭集为 `credential_not_started`、`gate_wait`、`metadata_check`、`vault_call`、`result_fence`、`http_prepare`、`http_wait_entered`、`response_headers_received`。`http_wait_entered` 仅表示进入 send await，不代表系统已发送请求。
- `termination` 闭集为 `stopped`、`deadline`、`returned_error`；只有实际绝对期限分支可记为 `deadline`，不按耗时推测原因。
- 取消冻结最后观察点；迟到凭据仍清零，不能绕过原配置／代际／权限检查。原错误、安全边界、超时及请求行为保持。
- Node 只接收已登记或刚取消句柄的安全闭集诊断；有界回收迟到接收句柄。Runtime 只补写对应现有调用行的诊断，保留状态、次数、已知用量和未知冻结，不恢复已删除记录，不改变任务或重试。

不通过 `internal_metadata` 接线，避免被生产配置比较误认作配置变更而自取消。不新增界面或公开 IPC，也不倒填旧 build22 的阶段。

## 最少验证与完成条件

1. MockVault 阻塞、取消和迟到返回，以及合成本地 HTTP 等待／响应头路径，验证实际阶段、冻结、清零和原安全检查。
2. 真实 Worker JSONL 与合成子进程验证取消快照可送达，不触发配置变化。
3. 真实 NativeModel 与内存 Runtime 验证取消前后竞态、跨句柄、无效枚举／额外字段和 canary，状态、次数、任务与冻结不变。

再执行受影响的既有期限／取消目标，保留首次失败；不重复旧完整套件。A、B 对对方源码和验证证据交叉复核，Root 复核集成契约、差异及必要记录。通过只关闭源码诊断缺口，不代表真实 API 工具闭环、Codex 或首发验收通过。
