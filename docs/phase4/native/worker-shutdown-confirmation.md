# Worker 退出确认窄修

原退出确认补丁 `8671843` 返回的只有 Codex 清理结果；Node/CLI 的 signal、wait 结果被忽略，Child 提前从 Option 取走，故未知回收可能变成确认成功，重试也失去句柄。无界 wait 还会阻塞失败反馈。这是 A 非作者源码审发现的阻塞。

实现 `2436d5f31b25ea26a15529d09b256e2f44bacd20` 只改 worker.rs：

- WorkerChild 保留 Child、最后信号状态、reap 状态和 signal 诊断。TERM 后保留原 1.2 秒协作停止期限，直到最后 KILL 前均不调用 try_wait/reap，避免提前释放 PID。
- 最后一次组信号后永不再对旧 PID/PGID 发信号。仅在 750ms 有界期限内 try_wait 并以 group signal 0 观察；必须 leader 已 reap 且 group 返回 ESRCH。EPERM/仍存在均不是成功。
- 未确认时返回错误并保留 context；重试只能观察。仅确认后才将 Option 置 None。Node 与 Codex 均确认才返回成功，工作入口保持关闭。
- 两个必要合成例使用随包 Node、固定测试脚本及同一 Node 子进程，没有真实 CLI/Codex；NoVault 对任何凭据调用直接 panic。旧抗拒 TERM 子进程例保持 PID/整组消失和 stop 内部小于 3 秒的断言，仅把其旧任意脚本布局改为生产要求的精确 managed 布局。

A 在项目内 CLT/offline/locked 环境完成 --lib --no-run 编译，未把它计为行为检查。主负责人在正常 macOS 工具权限下对同一已编译 binary 首次运行两个精确目标，2/2 通过，总计 16.55 秒；A 没有重新执行。主负责人随后逐条独立源码审，报告未发现新增阻塞。此结果仅证明受控合成进程的真实 OS 回收，不证明签名安装 App、实际 SDK 登录或活跃真实服务退出已验收。

首次输出原先没有重定向文件。主负责人从 exec/write_stdin 完成输出逐字转录为 operator receipt；公开证据准确标明其来源，不把它称作 A 独立原始日志或新一轮运行。源码、binary、编译记录及该收据摘要见 `evidence/phase4/native/worker-shutdown-confirmation.json`。

本轮没有修改 QuitGate、认证窗口规则、SDK/env/权限、版本或依赖。DNS 的平台通道仍由主负责人和 B 独立收口；这两个用例没有网络调用，不能用于证明 DNS 或实际 SDK 兼容。
