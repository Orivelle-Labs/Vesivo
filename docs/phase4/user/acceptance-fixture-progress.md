# 验收夹具与真实进度分离

2026-11-25，真实总矩阵已推进为 5 项通过、10 项未运行，并有实际 artifact 与独立静态审查引用。原负例夹具直接继承这些进度，导致预期“15 项必要验收均未运行”的合成场景受外部进度影响。这是测试夹具耦合，不是产品或签名失败。

本次只改 `acceptance.test.mjs` 当前 self-signed 夹具的初始值：15 个未退休必要项统一为 `not_run`、空 sources/evidence，artifact 置空，review 重置为未完成。三个已替代/移除行保持原样；旧 Developer ID 路径、全部 13 用例和原断言保留。生产 gate 和真实矩阵没有修改，真实 artifact 未复制到夹具。

一次验证临时使用主工作树的公开真实矩阵，SHA-256 `13ed695501eee7cead96d24ab2aa4fbe12789fd59dcb623f0e2124700bcbafe8`，5 项通过的输入状态被保留为来源记录。原 13 用例全部通过，0 失败/跳过；随后通过 `finally` 按原字节恢复 C 工作树矩阵，恢复摘要 `dbae181b988387d2d17cf51deda4f895efa2612d19864a0df3abafa654e47217`，生产 gate 和历史夹具摘要前后相同。

本轮仅为合成 gate 回归。没有重跑实际候选的 13 个行为例（Node 14 含外层），没有启动目标、签名、操作 Keychain、挂载、安装或真实调用。来源、源码、日志及恢复摘要见[定向回归收据](../../../evidence/phase4/ui/acceptance-fixture-progress.json)。这份作者收据不替代主对本次窄修的独立审阅，也不提升任何真实验收项。
