# build12 real-02 有限保存材料复核

B 从干净的 `6581af195d60ca6db2213dc43477e73a3807ddb4` 建立独立分支，按精确白名单只读保存JSON/JSONL、四份操作源码及ledger；另按Root追加范围核汇总更正和最终ledger快照。没有目录枚举、live DB、auth/data/冷备树读取或App/UI/SDK/OS/Keychain/网络/测试执行。未发现未解释的执行保存材料不一致。独立性仅限Root实际操作/捕获，不是Native实现独立审，也不为B参与的Runtime实现另盖章；Native实现沿既有C审查。

批准收据绑定计划SHA `5505fb04abc4f88e54d8514a2d8c31f8b01ce8d9c350d5070bb9c3c2abd597c4`、冻结源 `033df915cd588b8ceb777f0f5059d02c2db1036a` 的同一build12。许可是一个有界执行中的最多两模型回合，首个失败即停，不是失败后再试一次。该记录不新增许可，也不重复验包或安装。

七份完整快照均为3库33表、schema2/4/1。以本轮before-launch为前像，旧调用/上下文/任务/请求/grant/run/usage是最终精确前缀；调用3→4、任务4→5、请求117→133。Native全部7表全程相同，账号及配置身份、凭据引用、记忆、墓碑和动作账本保持。消息库仅checkpoint非递减和追加一次sync run，baseline/history不变。更早区间的本地撤销不在此次重新读库比较范围内。

恢复同绑定1次，90项scope集合保持，OAuth0；流程累计11、身份19。唯一窗口1页/0消息，身份20；读取时代理关闭、旧策略撤销。策略晚窗口80945ms激活，保留34396冻结及旧usage；预算累计模型5、单任务2、工具1、token65536、120秒、写0/跟进0/actions空。附加预算字段与旧值相同，没有借放宽断言重置额度。16条新产品请求均完成，方法计数与限定恢复、读取、任务及清理相符，没有发现或额外模型测试请求。

观测JSONL三条状态最多只有一个新模型调用、没有完整usage或工具。唯一尝试60061ms后failed，`model_auth_keychain_read`、known:false、预留11769；旧34396保持，总冻结46165，累计模型4/8。工具、第二轮、写入、Codex均0。保存上下文仅system/user。诊断对象不等于已报告用量，task tokens0也不是实耗0；固定诊断链仅将本尝试限定在凭据阶段、HTTP发送前，不能确定具体系统错误或证明已成功读取密钥。API/工具往返仍失败，未自动重试或退还次数/冻结。

最终全局暂停、代理关闭、五任务cancelled、policy禁用撤销、全部八grant撤销、受控群paused均已保存；after-normal-quit与stopped-before-quit数据库行完全相同。Root正常Q记录自有Native/worker/CLI剩余0，App退出码未捕获；B未现场观察或查询。停止依据是显式撤销和暂停，不以到期替代回收。

B初读ledger发现currentRuntimeTotals沿用上一段冻结组件及群暂停标记。Root保留前代bytes后只更正汇总；允许追加的校正记录、最终ledger快照与读取时当前ledger相同，34396＋11769＝46165、模型4、群暂停及关闭状态均与保存行相符，无新调用。初读没有独立计算其前代文件摘要，不冒称重读了ledger-history。此问题是汇总时效，不是运行DB额度重置或历史丢失。

独立比较两份已保存inventory：79项的path/type/hash/link target相同，权限无放宽，六处收紧为目录2/文件2/链接2。没有读取实际备份树；Root此次没有重开备份数据库，仅证明DB/WAL文件随全量字节复制相同。源码会哈希复制自有auth不透明字节，不能声称operator绝无auth字节读取或B做了备份逻辑复验。

Root首次比较漏列revision及budget附加字段的断言、更正说明均保留；现比较仍核无关settings和附加budget字段不变，更正新增调用0。清理时过宽AX过滤曾在私有输出暴露缓存会话名；本报告不复述，且不声称原过程全程脱敏。保存请求没有新discover，旧发现表不变；这不消除该输出范围偏差。

另据Root转述，Owner看到 `app.vesivo.client.[hash]` 前缀，与SystemVault服务前缀相符；实际hash、请求程序、字段角色、item及按钮未知，B未看提示或读取其报告。该有限事实不证明精确钥匙串项，也不授权后续重试。所有输入/源码摘要和有限结论见配套JSON，公共映射仍由Root维护。
