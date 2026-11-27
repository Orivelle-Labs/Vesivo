# 本机 API 凭据核对入口：源码结果

后续状态（2026-11-27）：同一组合源码已随 [build15 安装](build15-installed-status.md)，实际设置中已观察到按钮与说明，但没有点击，真实可读性仍为 `not_run`；[单次本机核对计划](build15-single-local-credential-check-plan.md)仍待本人批准。下文保留 e8 源码阶段历史截点，其中“当前 build14”和“下一步”不作为后续安装状态。

2026-11-27。组合源码 `e8a0677f7116d6b71025b297e36f92b27702bef2` 已实现手动“检查已保存密钥读取”和定向“停止等待”，必要离线目标及[非作者源码审查](upgrade/local-api-credential-check-source-review.md)通过，0 未关闭实质问题。当前安装仍为 build14，尚不含此入口；API 读取超时的系统原因及真实可读性仍未确认。

检查只接收当前保存 API 配置的指纹和明确本机访问同意，不检查输入框草稿。它复用生产凭据读取原语，密钥保持在 Native 内并由原有 Zeroizing 路径丢弃，不进入模型 HTTP。结果只说明本次可读或未确认，不设置模型 ready、不证明 API 连通或服务权限。既有非敏感 Native 收据和 worker revision 审计会写库，不能称为零数据库写入。

检查在排队前登记句柄、代次及60秒绝对期限；gate、审计和取钥共用期限。专用有界 registry 记住先到的取消，满时关闭新检查，不淘汰后复活旧句柄，也不取消同 ID 的生产模型。审计及取钥各最多一个真实作业，lease 到实际线程退出才释放。配置、维护、sleep/quit 和持久收据后的结果栅栏均保持。“停止等待”不等于 Security 调用已结束，60秒不构成 SQLite、管道或 OS 调度的硬实时终止保证。

A 的 Native 4批共12个唯一目标首过（9新、3个受影响旧目标）；C 的实际 SFC/Vue/Pinia 内存 IPC 首批11个唯一目标通过（9新、2旧）。C 最后静态文案与断言窄改只复验原 context 1例，不累计新目标；typecheck exit0 属该纯文本窄改前来源。Root 逐字核作者绑定并阅读实现，B 对最终固定源码和保存证据完成非作者审查，均没有重跑这些目标。MockVault、合成审计和 GUI 内存端口不代替真实钥匙串或端到端模型验收。

A 的格式准备器封套假设失败，在源码写入和测试前停止；Root 证据汇总器将 spec 日志误按 TAP 解析，在集成收据写出前停止。两份原失败单独保留，Root 只修正保存日志解析，没有重跑产品测试。全部来源、摘要与边界见[汇总收据](../../evidence/phase4/local-api-credential-check-source.json)，SHA256 `18064ae6033360743c9bb1e96bbeec4bdb5e3cb2ebe28e7dbdab3de3e0170b64`。

本轮实际 App、钥匙串取值、飞书/身份/SDK、模型及外部写入新增0，没有修改宿主配置。累计模型5/8、未知冻结57833保持，最后实际 API 为 build13 首回合 `model_auth_credential_vault_call_timeout`，Codex 仍为 build11 `managed_preferences_sync` 失败。原首次使用、升级和生命周期等缺口继续以[build14安装状态](build14-installed-status.md)为准；本项不完成整个首发目标，不推进 main 或公开发布。

下一步单独冻结、构建、签封并核对新候选，再按同一 App/数据/证书的既有本地升级范围安装。只有确切安装版和单次本机读取计划可审阅后，才请求实际钥匙串读取许可；本轮代码计划没有授予该许可。
