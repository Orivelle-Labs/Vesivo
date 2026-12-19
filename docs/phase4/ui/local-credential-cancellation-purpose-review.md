# 人工凭据检查取消用途：非作者源码复核

审阅完整区间 `fae6de178f13b80c1fb8bb21e201af67aac4f534..b9733fd7c2b29371176c8c0347bf908d281ea1ae`，包含首红及共享实际 reader 接线 `49a147b4cb9bd81bb7110e56a9c01ffa01794cbb`。C 非作者审 A 的两份 Native 源码，不重审 C 既有 UI。当前范围 **0 未关闭实质问题**；这是源码与保存离线证据结论，不代表已安装 build15 已修复或真实钥匙串可读。

实际 JSONL reader 的 state、RPC data 和嵌套 snapshot 进入同一 `accept_snapshot_or_reply`，上下文更新仍先于 callback/pending reply；同 revision 不跳过。EOF/异常 reader 结束调用共享 `reader_closed`，保留 stopped、全取消与 pending 清理。首红至最终的共享入口和四种帧变体断言逐字一致，测试不另抄取消谓词。

人工检查登记与状态栅栏使用独立 generation。`cancel_production` 保留原 Codex、生产 generation 和 active 推理取消体；paused/off/unverified/profile/DPoP 的原资格谓词及 `model_allowed` 不变，仅在明确 sleeping=false 时取消生产。sleeping=true、缺失或未知仍全取消。`cancel_all` 同时使人工 generation 失效并取消两域；原显式暂停、维护/模型配置、tray pause、sleep、quit、Worker stop/EOF 入口仍调用它。期限、指纹/结果栅栏、审计与取钥各1真实作业 lease、cap256 预取消记录、迟到 Zeroizing 丢弃、闭集无HTTP回包保持；lib/model/lifecycle/protocol 原文件未变。

A 保存的首红1例中四种帧均 Stopped/0 MockVault；修复后同例四种帧均 Readable/1 MockVault。最终分批通过 **4新＋8既有 local＋1既有生产期限/取消＝13唯一目标**；首红与绿重叠，不叠加帧变体或复验。C 核对2最终源、2首红源、作者收据及4原始日志摘要，没有重跑。C 静态比较器首轮误用结束标记，在报告写出前停止；仅修正该标记完成剩余比较，未改产品或测试。

MockVault/合成帧不证明真实 OS 进入、返回、系统提示、旧 API 超时根因或真实生产模型取消效果。未运行 App、Node/SDK、Keychain、CFPrefs、网络、测试、签名或安装，未读取真实数据/认证材料，也不返还或新增读取许可。精确摘要与归属见[收据](../../../evidence/phase4/ui/local-credential-cancellation-purpose-review.json)。
