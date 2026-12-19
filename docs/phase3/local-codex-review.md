# 三期独立复核 · 旧版模型运行环境

[本机 Codex 工程检查](../../evidence/phase3/local-codex.json)验证了打包资源、工作进程与原生接口。该记录形成时，真实服务验收尚未完成。

[后续受限检查](../../evidence/phase3/codex-limited-acceptance.json)记录了实际启动、环境隔离修复和重建。当次记录停在等待手动解锁的界面，已消耗 7 次准备机会，推理请求为 0。后续取得的业务结果单列在[最终交接](local-codex-handoff.md)。

[三期工程检查](../../evidence/phase3/engineering.json)还覆盖了模拟回收不确定时停止新调用、拒绝缓冲中计划和串行接受结果。这些故障通过受控测试复现，不能推断真实系统也发生过同类故障。
