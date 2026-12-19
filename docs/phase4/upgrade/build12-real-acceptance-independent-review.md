# build12 real-01 保存材料独立复核

B 从干净的 `e050b1a6b71301e01961e3ee0739652477edb49f` 建立独立分支，只读精确白名单的27份JSON和6份操作源码，在内存比较保存行。未发现未解释的材料不一致。未枚举目录、打开SQLite/live profile/auth/ledger/冷备或执行操作脚本、测试、App、SDK、OS查询、Keychain、网络和模型。

执行绑定冻结源 `033df915cd588b8ceb777f0f5059d02c2db1036a` 的build12，批准收据绑定计划SHA `c46e3df5592ed8b79cca970b765fb45a2d00cc60e182e7a4f52b5de3da180736`。两次启动保存元数据为同一Native、显式专用目录、各1个Native及其worker，关系相符；B不重复验包或安装。Native实现独立性沿用C `50fcc910a005b091063ce1437a10abf017e0ee7a`；B曾贡献Runtime，本记录仅独立审Root操作/捕获，不给自身实现另盖章。

八份完整快照保持3库33表、schema2/4/1。旧调用、任务、上下文、请求、运行、grant和usage均为最终精确前缀；调用2→3、任务3→4、请求102→116。Native全部7表全程相同，账号/profile身份、凭据引用、恢复行、记忆、墓碑和动作账本保持。消息库仅checkpoint非递减及追加一次sync run，baseline/history和旧账本不变。

同完整绑定恢复1次，90项既有scope集合相同，OAuth/新应用/ResetSecret均0，流程累计10、身份17。首个新grant在0窗0页时撤销，替代grant仅收窄历史起点、不延长期限；新增两行grant不等于两次读取。实际仅1窗/1页/0消息、身份18，agent关闭、旧策略撤销。新policy激活晚窗口94196ms，保留22640冻结及旧usage，预算4/2/1/49152/120秒、写0、跟进0、actions空；只新增一个owner_gui任务。

唯一新API尝试60047ms后失败，诊断为 `model_auth_keychain_read`，工具/第二轮/外部写均0，只有system/user上下文。usage对象是known:false、reservedTokens11756及本地诊断码，没有总用量或已报告分量；旧22640保持，总冻结34396，累计模型3。固定精确auth映射及既有Native源审将该尝试限定在凭据阶段、HTTP发送之前；具体系统原因及本人报告的授权提示仅归Root/本人观察，B未查询。模型/工具往返及密钥读取成功均未通过。

首次取消入口、暂停/off点击后，保存值仍waiting_owner、paused=false、agent=true；不写成已落盘，也不归因产品缺陷。Root首次Q记录自有进程0，清理重开时身份unverified，首次被拒操作commandExecuted=false。后续才保存全部任务cancelled、全局paused=true、agent=false，调用及冻结不变。最终快照19:09:25.635（+08）时，raw policy仍enabled=true/revoked=false、used grant仍allowed、会话paused=false，19:10期限尚未到。停止依据是global pause/off、任务取消及Root正常Q自有进程0；App退出码未捕获。本地清理不完整，不能记全撤销或快照时已过期。

Root首次预检strict比较原始SQLite行与JSON对象失败，原输出保留；更正仅复用已存快照，无新DB读取。watcher的returnedUsage只表示SQL非null，不能把诊断对象当reported usage；首次错误汇总及更正保留，产品账本未改。B首轮另误把19:10期限当作快照时已过期，保留首结果，只窄核更正时点，未重跑全轮。

冷备79项/6处权限收紧/2条链接及相等结果只引用Root记录，B未重验。捕获源码会只读实际/备份SQLite，并哈希复制自有auth不透明字节，不可称operator零DB或auth字节读取。原newSdkActions:0单独只说明捕获未新起程序；Feishu官方CLI确实执行恢复/身份/窗口。Codex未启动沿Root无Codex动作的序列及Native表无新增检测/登录记录，不冒充额外SDK OS查询。本次独立输出不含联系人、完整账号/任务ID或任务全文，不对Root原始断言输出作全域脱敏保证。

本轮在首个API失败后结束，第二回合未执行。新重试意图不等于量化许可；本审阅不授权重试、补身份、清冻结或提高预算，不关闭API/Codex往返、完整清理及其余首发缺口。摘要与来源见配套JSON。
