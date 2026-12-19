# 三期完成审计 · 实机观察的边界

[三期验收](../../evidence/phase3/acceptance.json)按当时调整后的范围记录 24 项通过。其中 `native.lifecycle` 仅覆盖有直接依据的生命周期行为。

- [原生观察](../../evidence/phase3/native-observations.json)及[后续实机记录](../../evidence/phase3/real-preparation-20261124.json)覆盖窗口驻留和恢复、本人协助的菜单操作、正常退出、重启、释放实例锁及自有 SDK 进程回收。
- 最终检查发现 0 个遗留的自有 SDK 进程，另有 6 个无关桌面进程被排除，未触碰。
- 当期真实物理睡眠和唤醒仍为 `not_run`。二期曾在其他构建上观测到的睡眠事件不能代替三期结果。

任务完成的依据及各自的例外见[三类真实业务](real-acceptance-plan.md)。
