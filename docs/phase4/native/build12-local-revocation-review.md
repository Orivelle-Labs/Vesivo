# Build12 本机撤权保存材料复核

限定复核未发现实质问题。A 从 `a9b4a8ee8ab56132b05c5bd8900a6575bbe0c24b` 建独立分支，只读指定8份既存 JSON 和3份 Root 操作器，并在内存独立比较保存行。此“非作者”范围仅指 Root 操作器与保存材料；A 是 Native 实现作者，本记录不重新盖 Native 独立验收章。冻结来源/Native pin 与计划和启动记录相符，输入及操作器完整摘要见同名 JSON。

3库33表中29表全等，精确变化仅 client/agent_policies、grants、requests、settings。政策只改 enabled=false、revoked=true、version+1，其余字段与行元数据精确保留。保存材料证明仅1账号，7个 grant 全绑定保留的 activeKey，现全部 revoked；其他 grant 字段不变。旧请求全留，只新增1条 complete、error_kind=null 的 connection.disconnect。设置只改 connection 的 oauth complete→disconnected、固定提示“本地连接已暂停，数据保留；未执行平台退出或撤权。”及非递减整数 revision，其余连接值、设置键和行元数据相同。

暂停true、代理false、4任务全cancelled、旧model calls3、未知冻结34396保留。Native7表、消息、绑定、凭据引用、上下文、任务、记忆和群权限行逐项相同；不能据此称群 paused=true。保存行比较不证明 DDL、索引或触发器。

操作器将范围限定为现有“断开本机连接”，排除 clear-config/erase-all。Root 记录确认框及成功提示；Native31572/worker31586各1，parent/group关联一致；正常 CmdQ 后 OSquery0、自有Native/worker/CLI0、无退出后App AX查询，App退出码仍为null/未知。A未重跑这些观察，也未重新打开操作器所引用的上游许可、ledger或安全材料。无新增restore、identity、OAuth、SDK、模型或业务调用由Root报告，本地请求与模型账本变化亦符合该限定区间。

新冷备仅审源及保存结果：Root记录79项、6处权限收紧、2条固定vendor链接不跟随、字节/类型/路径/目标一致、源未变；未重开backup数据库、未请求新的Keychain值。备份程序将自有auth文件作为不透明字节复制和哈希；A未读取这些文件、冷备树或实时数据库。既有自有登录和API/Codex引用保留，不能当作平台撤权或凭据往返通过。

审阅结构预览曾误输出消息库键的账户派生后缀，没有输出行、配置值或凭据值；本记录不含该后缀，后续输出均规范为messages，原工具结果不改写。此为A的审阅输出偏差，不归为产品问题。

仅新增这两份记录，无现场、系统、签名、SDK、网络或测试执行，无产品变更。本次是已批准real-01结束清理；不批准numeric5505提案，不代表已做API重试，也不提升完整凭据、首次用户或生命周期验收。
