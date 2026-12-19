# Native 模型凭据脱敏诊断

代码固定于 `47f9936e4c759f1814e3845670dc6716718d8f62`，仅两份产品rs及一处旧Codex/API合成fixture参数适配。A为Native作者；此为实现及离线验证记录，不是独立验收。Root另负责精确桥白名单。Native仍只返回kind/message；15个静态文案由5个stage×timeout/job_failure及vault_call专属5个returned桶组成，不增加任意diagnostic字段。SDK四个状态常量及其余other只映射固定词汇，原OS数值/文本、账户、service、路径、URL和密钥均不进入诊断。

普通SystemVault.get/model.test保持原文案；仅get_for_inference在同一次Security读取返回错误时分类。marker只表示Rust到达点，期限采最后marker，不证明系统服务接收或具体阻塞根因。元数据/绑定错误、取消、单绝对期限、单在途lease直至真实结束、迟到Zeroizing丢弃、发送顺序、预算、权限、沙箱、机器策略均保持；无自动重试。过去generic失败不能被倒推为新阶段。

最终7个唯一目标通过：新增词汇/未知status/canary1、合成凭据成功/错误/metadata保护1，以及旧deadline/cancel、cap/gate/有效晚key零HTTP、HTTP成功、Worker整体回包、Codex/API选择各1。Worker在fake Vault释放前1012ms回包；有效迟到key的loopback连接数0，lease在真实合成作业结束后确认清空。所有输出来自合成Vault、项目JSONL/假Codex及本机loopback；无真实Keychain、CFPrefs、SDK、远端服务、GUI、签名或安装。

保留两个执行/审阅修正：首纯2过后发现普通getter文案影响面，收窄入口并对最终字节重验纯2，不叠加次数；旧Codex目标首选择器误用codex::tests，0test/exit0被计数检查识别并排除，只改process_tests后1/1。其余目标首过，无行为断言失败；Cargo零测试bin亦不计通过目标。日志、命令、源/二进制/公开SDK缓存摘要及精确私有位置见同名JSON，原日志不覆盖。
