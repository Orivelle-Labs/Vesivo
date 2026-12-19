本次为 B 对 Root 固定组合 `e8a0677f7116d6b71025b297e36f92b27702bef2` 的非作者源码及已保存合成证据审查，0 个未关闭实质问题。Native 原提交为 A `71b07d6e9854c06da535e4894aa5833b0dd52945`，UI 原提交为 C `2e49c42c03a33816bff49edda197b5cf83fd661e`，共享契约为 Root `6a5821f61996aaa68acffdc59ae116e4547a7c5c`。仅核本次增量，不重审 B 曾参与的旧 Runtime/桥实现。

检查在等待 global gate 前登记 ProductRequest ID、代次与固定 60 秒绝对期限。专用 registry 最多 256 项，协议 ID 最长 160 字节；预取消不占全局收据、不淘汰旧项，饱和关闭新检查。取消通过可信主窗/严格协议后旁路 CAS、gate、worker、metadata 和 claim，只作用于该检查，即使与生产模型同 ID 也不取消模型。取消先于 check handler 到达仍被记忆，未假定 invoke 顺序。

gate、native.bump 审计和凭据读取均受同一期限/取消控制。审计与实际取钥分别 cap 1，lease 保留到各自线程真正退出；超时后的审计回包不会续读，晚密钥沿既有 Zeroizing/receiver-closed 路径丢弃。sleep/quit、取消代次、配置指纹和结果接收栅栏存在，持久 finish 前后再次核 readable。原 infer、infer_codex、api_credential、infer_inner/解析区段及整个 model.rs 字节保持，未改变 SystemVault 或生产推理保护。固定期限不是 SQLite、管道调度或 Security 调用的硬实时终止证明，退出与停止等待也不代表底层调用已结束。

本机分支直接返回共享闭集 readable/unconfirmed+reason，不进入模型 HTTP、通用 metadata/snapshot 分支，也不传密钥、长度、摘要、account/service 或原始错误。既有 claim/finish 和 native.bump 会留下非敏感收据并推进 revision，不能称零 DB 写；收据状态不替代最终可读结果。UI 只发送已保存 fingerprint 与显式同意，内部 UUID 在 invoke 前可供定向停止；busy 不禁 Stop，配置/账号/页签/卸载清结果并拒收迟到回包。闭集解码、不吸收 snapshot、不因 conflict 自动 refresh，ready、配置、用量与冻结无新增赋值。

A 的 4 批首过合计 12 个唯一目标（9 新、3 旧），C 首批 11 个唯一目标（9 新、2 旧）；两者各自计数，不合成端到端验收。C 最后静态 fallback/assert 窄改仅重验原 context 1 例，不新增 unique，typecheck exit0 属窄改前作者记录。A 格式准备器封套失败发生在源码写入/测试前，单独保留。源码、两收据和列明日志 SHA256 均匹配；Root Native cherry 与 A 原提交相同，UI/契约与此前已审字节相同。fixture 为 MockVault、合成审计及真实 SFC/Vue/Pinia 的内存 IPC，不证明真实 OS 读取、调用结束或根因。

B 未重跑测试、格式器或任何 App/SDK/CLI、系统、Keychain、CFPrefs、UI、网络操作，未读真实 profile、数据或凭据。本实现尚非已安装入口或真实可读性结果，模型累计 5/8 与未知冻结 57833 的既有基线不因源码审查改变；实际读取、系统提示和后续模型复验仍需另行获批的明确范围。
