# Build 13 API 凭据超时：作者来源说明

本说明只解释冻结源码 `a3a5414f6eea7b91171b1ff335f480d89d5db18b`（tree `55c43912c9e22a8012379394776b1391a732b140`）。A 是 Native 实现作者，本文不是独立代码审查或运行验收；未读取实际 runtime、账号、凭据或系统配置，未重跑测试或调用系统服务。

Root 提供的脱敏事实是：build 13 本轮模型尝试在 60047 ms 后以 `model_auth_credential_vault_call_timeout` 失败，`known=false`，新增冻结 11668，工具、第二回合、写入均为 0；随后撤销并正常退出，Root 观察自有进程为 0。这些是 Root 的现场归属，不是 A 重新观察。60047 ms 是外层观测时长，不能写成某个 OS 调用耗时。

| 冻结源码位置 | 可核对的含义 |
| --- | --- |
| `src/client/native-model.mjs:26–36,57–60` | 只有 `kind=auth` 与整句固定 Native 文案精确相等才映射该 code；不采信传入的任意诊断字段。 |
| `src-tauri/src/model.rs:400–425` | `vault_call` 写入前已取得 `secret_gate`，完成当时的模式、指纹、已保存配置及取消/期限检查；标记写在 `get_for_inference` 调用之前。 |
| `src-tauri/src/agent_model.rs:99–124,354,396–408` | `timeout` 在凭据等待期限分支采样最后一个 Rust 原子标记；它不是 Security 返回错误类别。 |
| `src-tauri/src/agent_model.rs:542–586` | 必须先成功取得凭据，再检查取消、当前授权、期限及指纹，之后才执行模型 HTTP `send()`。 |
| `src-tauri/src/agent_model.rs:489–531`；`src-tauri/src/model.rs:423–430` | 每 Store 最多一个在途读取作业，lease 随实际作业结束释放；迟到结果由后置检查和关闭的 receiver 拒绝，密钥由 `Zeroizing` 丢弃。后台读取作业没有 HTTP 路径。 |

以 Root 报告的精确分类为前提，本轮该 Native 推理路径在模型 HTTP dispatch 前退出。这是发送顺序的源码结论，不是抓包，也不覆盖其他进程或历史请求。当前标记证明 Rust 到达调用边界，不能证明 OS 已接收请求、系统提示出现或用户作出何种选择；不能据此认定默认钥匙串缺失、权限拒绝、系统服务故障或死锁。调度可停在标记与调用之间；Security 也可能已经返回，而异步方尚未采纳结果。因此 `vault_call/timeout` 不能单独证明采样时仍阻塞在 Security 内部。

`SystemVault` 的可定位源码链是：数据目录派生本应用 service（`model.rs:29–37`，本文不读取或记录实际值）→保存配置提供 account→单次 `security_framework::passwords::get_generic_password`（`model.rs:59–61`）→仅在返回错误时转换为固定五类（`agent_model.rs:139–166`）→成功结果进入 `result_fence`（`model.rs:428–430`）。这段本应用代码不读取宿主 SDK 配置，也不枚举或修改默认链、搜索列表、信任或权限。现有证据只能定位上述 Rust 边界，不能归因到框架/OS 内部具体等待点。未观察到 returned 类别，不等于已证明 Security 没有返回过；本次没有可据此提出的权限或配置变更。

没有新增实测方案、额度请求或自动重试。机器策略、沙箱、授权、期限、预算、凭据访问和发送顺序均未修改。三份实际阅读源码的 SHA-256 及逐项归属保存在同名 JSON 中。
