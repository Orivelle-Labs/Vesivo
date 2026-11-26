# API 推理凭据等待的期限与取消

最终代码 `26e8e81427574e6f4430a7dd346ce5c20f7f35a9`（实现 `fa26661abd3cb55d63fa1976f74543a8538f84c4`），基线 `21fa00882fe895a1d7498d4c70ceb8dd00ec87df`；首红 `26de7a793bd98cfa8d66b4507cd8a115c7428cc7` 保留。实际 API 61.519 秒未回包的具体原因仍未知，本修复不把它写成 Keychain 实因。

原 `infer_inner` 在 current-thread runtime 内同步等 `secret_gate` / Vault，Tokio 期限与取消不能在该同步段被轮询。首红用生产 infer、外层 std 计时器验证：1 秒期限后观察 1505ms、主动取消后观察 305ms，均未在 fake Vault 释放前返回；完成清理后才触发原失败断言。其非 UTF-8 key 只保证该红例不发 HTTP，不用它证明有效晚 key 的安全性。

修复只让 API 推理用一个受 Store 计数的专用 std 凭据线程/oneshot；最多 1 个实际读作业。线程持 lease 到真实读/交付或丢弃结束，超时后继续计数，后续读拒绝排入。获得原 gate 后、Vault 读前和 Zeroizing 包装读后都核取消/同一绝对期限/receiver 关闭；晚 send 失败携带的 Zeroizing 结果也显式 drop。凭据阶段到期沿用原固定 auth 提示，HTTP 使用剩余期限并保留 network 类别。未改 API ready、SystemVault 提示或权限、沙箱、strict、机器 guard、支持程序、授权或预算。

save/delete/credential/test 未发现 DB Mutex 跨 Vault；secret_gate 会跨 Vault，API metadata 不取该 gate。仍不承诺强杀 OS 调用，也不把及时失败回包写成 OS 读线程已结束；同步 SQLite/metadata/pipe 不是本次全局墙钟保证。配置保存/固定模型测试等原同步路径也未整体重构。

| 批次 | 实际结果与边界 |
| --- | --- |
| 首红 | 1 个新增目标预期失败，原始日志保留 |
| 首次修后编译 | 2 处旧 fixture 调用需 Arc/check 参数适配，0 测试执行 |
| 适配后首绿 | 原红 1/1，deadline1003ms/cancel0ms |
| cap 默认工具 sandbox | 原红加 lease 清理版通过；cap 在 loopback bind 即 EPERM，尚未进入推理 |
| 正常权限 cap + Worker | cap/gate 首过；Worker 在初始 metadata 阶段返回 unknown，尚未进入模型/Vault；未捕获原 stderr/拒绝路径，通道结束是作者推断 |
| 规范化 Worker | fixture root 先 canonicalize，生产精确布局/策略不改，1/1；后再强化完整计时窗口 |
| 最终正常权限 | 严格 Worker + 4 个必要旧 API + 2 个旧 Codex/API mock，7/7，129 filtered |

合计 **3 新唯一 + 6 既有 = 9 个已通过目标**，不累计内部场景、重复批次或 compile-only。有效合成 ASCII key 在超时后保持 context/策略有效时释放，cap/gate 与 Worker 的真实受控 loopback 接收数均为 0；清临时库前观察真实读 lease 已空。Worker 从发送 start 前计时 1011ms，在 key 仍等候时通过原 begin_model→runtime Drop→sync_model_metadata→实际 JSONL 通道交付 auth 失败，未增加 readiness 变化。使用项目缓存 Node，CLI 只占精确路径且未执行；不等同签名 App 或真实 SDK 通过。

两个旧 Codex 用例执行前，仅在本来全合成的共同 Fixture 显式注入既有 unmanaged_fixture，防止离线测试查询宿主 CFPreferences；生产默认 guard 与其专门 managed 负例文件逐字未改。原断言保持，未跑无关 usage/parser/全套矩阵。

所有真实 SDK、Keychain、CFPrefs、远端服务与模型调用均为 0；仅有合成 loopback/Node 协议操作。精确命令、首失败分类、逐份日志/最终源与 binary 摘要见 `evidence/phase4/native/api-credential-deadline.json`。C/B 非作者审阅另行记录，A 不自盖独立章。

C 非作者审阅发现插入新 Worker 测试时旧 responsive 用例的 macOS cfg 被错附；`26e8e81` 仅补回原属性，新用例也维持 macOS 限定。产品与本机已测函数体未变，按 Root 明确指示不重复 macOS 同态测试；公开收据保留 tested fa→final 26e 映射。
