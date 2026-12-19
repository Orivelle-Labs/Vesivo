# 6/7/8 准备工具独立源审

2026-11-25，A 原生负责人；独立只读审查 B 的工具源码 `738beec1db2ba51c06843ed727516e6f8916b83f`，方案和原始收据固定于 `6bc50f9c1c70969e67e1201e343faa30c5401b96`。范围为 `test/phase4/backend` 下五份新增文件及 `self-signed-real-acceptance-plan.md`；没有产品源码变更。

结论：没有发现确定阻塞。已核对以下边界：

- run 名固定在项目 `.local/self-signed-upgrade`，逐组件拒绝目录链接，文件拒绝链接及多硬链接。marker 绑定规范路径摘要、合成账号与 localhost 模型；快照前要求 App 完全退出，并拒绝不同身份、模型配置及未来 schema。原始快照留在忽略目录，CLI 只输出摘要/计数。
- 种子保留已用与 unknown 冻结、暂停/接管、取消和 unknown 任务、记忆删除及来源墓碑、游标/UUID、accepted/verified/unknown 账本、非活动 API 引用、Codex 配置及原生收据。升级比较覆盖全部持久表/行，只允许已知 messages 0→1 与非递减 UI revision，没有忽略预算或凭据表。
- inactive API 基线准备只面向停机合成 fixture；要求成功的同 fixture 固定探针、旧 App completed `model.test` 和暂停/代理关闭，仅恢复已 seed 的 `active_model.protocol`，不修改 generation、credentials、收据或用量。真实旧/新 Keychain ACL 验证分别在升级不变性比较前后执行，避免模型切换正常变化被误当升级变化。
- 凭据探针仅绑定固定 loopback，限一次精确固定测试请求、有限请求体及期限，不保留认证头/密钥/请求正文，也不访问 Keychain。不接受任务推理或工具字段，明确 `realModelAcceptance=false`。未把纯函数单测冒充真实监听或真实模型。
- 两回合准备测试使用生产 ClientService、NativeModel 桥、AgentRuntime 与真实本机 memory_search 结果；平台与模型传输均为合成。首次上下文不含合成答案，下一回合消费对应工具结果；有限 baseline 耗尽后没有新增读取。真实方案仍需本人身份/会话/许可，使用累计预算，先由 GUI 终结 API 任务再切换 Codex，不重置 usage 或冻结。
- 生命周期比较仅放行快照时间内精确 +1 sleep/+1 wake 及非递减 revision，并要求暂停/代理关闭和其他持久行不变；输出明确不证明实际系统睡眠。活动收敛另需许可及直接证据。

独立核对了五份工具及作者增量日志的 SHA-256，并保留其首次生命周期准备失败与修正通过的区分。作者有八个新增用例的通过来源；多轮重叠执行不相加。本审查未重复这八例，未监听端口、启动 App/SDK/Codex、访问 Keychain、联系飞书或模型。固定摘要见[独立收据](../../../evidence/phase4/native/independent-self-signed-review.json)。

本记录只关闭准备工具的独立源审要求。真实 API/Codex、0.3.0→最终签名安装包升级、凭据 ACL 及实际 sleep/wake/在途收敛仍为 `not_run`，不能用方案或合成账本替代。
