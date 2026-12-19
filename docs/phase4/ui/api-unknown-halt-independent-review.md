# API unknown 停止计划：非作者限定复核

C 只读复核 B 的产品/测试提交 `a7f7b543d412de96e46c6623638a2cd8ba611947`，基线 `0387cd7a98850b4175c8dd7d86c8ef6c13138664`，以及仅补作者说明/收据的 `4681c1195e83aeece952cd78815db5dc9f607940`。范围内0个未关闭实质问题。C 未修改产品源码或作者记录，未执行测试、AgentRuntime、App/SDK、GUI、网络、Keychain 或实时数据库。本审只针对 B 本次 unknown 收尾差异；C 曾贡献的既有模型认证分支未改动，不计为本次独立源审对象。

生产差异限三处 unknown 收尾与一行说明。`#infer` 在校验 usage 后，未知 totalTokens 仍记录已实际提供的 prompt/completion 分量、known=false、本轮预留与次数；不把分量之和或估计当完整 total。事务保存后先抛固定 permission 原因，再到 `return reply`，所以 `#run` 的模型 message/toolCalls 解析及计划持久化路径不会收到本轮 unknown 计划，也不会继续该计划的工具或下一次推理。当前信息版本/终态/正文删除保护保留；有效当前任务清空未发送 pendingCalls/result，模型步骤标为 failed，运行捕获落到 waiting_owner。call 的 completed 只表示响应已返回，其 known=false 与冻结仍保留，不表示实际用量已结清或工具已执行。

原预留分支、额度阈值、模型/工具次数预留、矛盾 usage 校验和认证边界没有改动。旧冻结不释放，已提供分量仍记当前 task/call，既有 policy 历史分量字段不重算。Codex 在这三处的布尔结果、固定原因及剩余额度冻结语义与原代码等价；known API 仍走原结算与执行路径。这里停止的是本次 unknown activation/计划，未新增账号级全局停用策略，也不赋予后续操作许可。

新增 fixture 使用实际 AgentRuntime、本机 memory_search 和 SQLite `:memory:`，模型端口仅返回受控对象，数据均合成。缺失 usage、仅有分量两例覆盖1次模型、0工具、0第二轮、未发送计划不进入上下文、静默 kick 不重试；取消后新旧预留与次数保留。11200只是合成历史冻结哨兵，旧 call/task 原行逐值比较不变，不能当作对真实验收库的复核。known API 对照将真实本机 memory_search JSON 放入第二个合成模型请求，结果为2次模型/1次本机工具，旧11200保留；owner_gui 任务保持 waiting_information，没有把模型说明当业务交付。耗尽读取 grant 与 host 断言同时限制身份/消息窗口/外部写入为0。

已保存日志的来源与首失败归属如下；C 只读取并核摘要，没有重跑：

| 阶段 / B保存文件 | 结果 | 归属 |
| --- | --- | --- |
| 原源 `first-failure.log` | 0通过/1失败，实际本机工具1、预期0 | 新负例确实暴露旧 API 缺口 |
| 修复后首轮 `targeted-final.log` | 新3例中1通过/2失败 | 文件名保留；两个失败是新 fixture 的过强假设，并非完整成功日志 |
| 仅纠正断言的 `targeted-correction.log` | 2通过/0失败 | 当前分量不应累计进旧 policy 历史字段；owner_gui 往返不等于 completed，仅重验这两例 |
| `existing-targeted.log` | 3通过/0失败 | 既有缺 usage、部分分量 API 与 Codex 部分分量目标；既有测试字节未改 |

最终覆盖为新3个唯一目标加旧3个唯一目标，共6个唯一目标，成功来源为首轮的1项、纠正后的2项和旧3项；不是修正后一次6/6运行，不叠加首失败或复验。作者提供的首轮 fixture 摘要为 `f9275959…5025`，最终固定 fixture 为 `571b457d…1cfe`；运行时在断言纠正前后均声明为 `fa51ede8…3711`，并与本次固定源码摘要吻合。初稿 fixture 源码版本归属取自作者固定收据，C 未读取该初稿源码；首轮日志的两个具体失败、最终断言及原运行时分量/任务完成规则相符。缺 usage 例纠正前后的期望历史值相同，未重复执行该已过例。

完整源码、四份日志、作者说明/收据的摘要与命令映射见 [独立复核收据](../../../evidence/phase4/ui/api-unknown-halt-independent.json)，作者记录见 [B说明](../backend/api-unknown-usage-halt.md)。本次结论是固定源码/fixture及保存离线日志的一致性复核，不是 C 新执行的回归或实际 API/Codex 行为证据；未构建或安装新包，不能追认为既有安装包已修复，也不提升真实模型、签名环境或首发矩阵。
