# build12 安装与本地验证结果

2026-11-26。1.0.0/build12 已用同一 Vesivo 专用证书签封、完成最终 DMG 独立检查，并安装到 `/Applications/Vesivo.app`。本地数据保持及部分生命周期已实际验证。随后分别按本人批准的两份增量方案执行已有飞书恢复、唯一读取和各1次 API 生产尝试；**两次均在凭据读取阶段失败，真实模型工具往返仍未通过**。最新执行已完成取消、暂停、关闭代理、策略及全部读取许可撤销、群暂停和正常退出。模型累计4/8、未知冻结46165，Codex没有新增动作。

冻结源码 `033df915cd588b8ceb777f0f5059d02c2db1036a`，tree `4bf3279f5ae69af1059fe7cd54cc5b94d5384c30`。DMG `.local/phase4-self-signed/candidate-13/Vesivo-1.0.0-build12-arm64-self-signed.dmg`，SHA-256 `6e06b16f108cd0dd3f3a3544d1b9eb778ee93913e661a47a615ad80c1e9a47e7`；Native `89443856207bf6a006acaddb72b44b07f40f9afd5e8cc8d57e27faf9c97f4a20`，manifest `922354708cbdaef9469bc2d8139353ec4d6e1fa9658562e25f2ca5f5826dd7f1`。

本版修复了可由合成阻塞 Vault 复现的 API 凭据等待期限缺口：每 Store 最多一个实际读取作业；凭据等待和 HTTP 共用绝对期限，取消或到期后及时返回，迟到密钥清零丢弃，不续发 HTTP。系统凭据调用本身不能被强杀；该修复不构成所有 SQLite/管道操作的硬墙钟保证，也不证明 build11 的61519ms失败由钥匙串造成。3个新增及6个必要既有目标通过，按9个唯一测试计数；C 非作者源码审查关闭。见[修复与测试](native/api-credential-deadline.md)、[独立源码审查](ui/api-credential-deadline-independent-review.md)及[工程证据](../../evidence/phase4/build12-engineering.json)。

签名仍使用 Downloads 内专用材料，私钥未进入 Git。临时签名链清理后严格验证通过；C 对最终 DMG 单次只读挂载，核对四个签名、34文件、16目录、27资源、18份 worker 和相同 Guide/Notices，未发现未关闭问题，并确认卸载。没有 Apple 公证，Gatekeeper exit3 拒绝，不能记作默认保护首次下载或干净安装通过。见[签名证据](../../evidence/phase4/build12-code-signing.json)及[最终产物独立检查](ui/build12-artifact-independent-review.md)。

安装器首次运行因用 JSON 序列化比较库存对象而误判字段顺序，在挂载、暂存和替换 App 前停止。79条目结构、字节、模式及链接目标实际一致，旧 App 未变。首失败脚本、记录和第一版绑定均保留；只将布尔比较改为 `isDeepStrictEqual`，重新绑定并经 B 审查后才继续。修正版在替换前再次核对完整 live-data 库存与已关闭冷备相同；这不是跨进程原子锁。最终安装成功，挂载已卸载，旧 build11 App 及完整冷备保留。见[本地升级证据](../../evidence/phase4/build12-local-upgrade.json)。

本地 build11→12 区间的3库33表逐项比较通过：32整表相同，仅连接身份按既有启动规则从 verified 变为 unverified、恢复提示为固定文本及 revision 非递减，其余设置和行保持。模型累计2、任务3全部取消、记忆1、未知冻结22640（11200＋11440）保持，全局暂停、代理关闭。API 仅观察已保存的安全元数据，未回读密钥；完整 API/Codex 凭据往返及代表性0.3升级仍未证明。Root 执行实际安装、GUI和OS检查，A 独立复核保存材料与 Root 操作脚本；A 是此次 Native 修复作者，Native 实现的非作者审查由 C 承担。见[A 保存安装材料复核](native/build12-installed-runtime-review.md)。

实际同一已安装二进制重复启动后次进程 exit0，原 Native/worker 保持各1；CmdW 后无主窗口而原进程保留；再次运行同一二进制恢复原窗口，未产生新 worker。随后正常 CmdQ，OS查询自有 Native/worker/CLI 为0，App退出码未知，没有退出后 AX 查询。该区间未启动 SDK，此结论来自操作与源码范围，不冒充本区间额外 SDK OS 查询。**恢复方式是重复启动二进制，未实点菜单栏；也未进行真实睡眠。** 见[生命周期子项](../../evidence/phase4/build12-local-lifecycle.json)，整项仍未通过。

[原 build12 增量方案](build12-next-api-acceptance-plan.md)全文摘要 `c46e3df5592ed8b79cca970b765fb45a2d00cc60e182e7a4f52b5de3da180736` 已由本人批准并执行。恢复只沿用同一已有本人完整绑定，90项scope集合相同、缺失0、OAuth/新应用/Secret重置0。身份17用于恢复，身份18用于唯一近期窗口；窗口18:48:15.994开始、18:48:17.155完成，从18:48:00起点读取1页、0消息，原baseline/history与游标保持。一个较早起点的未用许可在读取前撤销，记录及0窗口用量保留，只收窄后运行一次，未重置已用窗口。策略于窗口完成94196ms后保存，同policyId、旧usage和22640冻结保持；累计模型4、单任务2、工具1、token49152、120秒、actions空、写入及跟进0。见[恢复与窗口](../../evidence/phase4/build12-feishu-real-restore.json)。

只创建一个新的owner_gui合成任务，API仍使用原服务、gpt-6.1-luna及本人已批准的服务默认档位。第1次生产尝试60047ms后失败，诊断 `model_auth_keychain_read`，未取得完整用量，工具0、第二回合0、外部写入0。未知用量保存为 `known:false`、11756预留及固定诊断对象，不是已报告usage；watcher曾只用SQL字段非null作展示判定，该判定已留存并更正，产品账本没有改动。A/B从本地精确映射与Native顺序推导本次HTTP发送前失败，未作网络抓取，也未定位线程/锁/Vault中的具体等待层。见[API失败](../../evidence/phase4/build12-api-real-attempt.json)及[源码边界与作者归属](native/build12-real-api-source-boundary.md)。

本人报告当时出现钥匙串访问授权提示，随后说明已点击“始终允许”并提出重试；提示项目和程序名称未记录，不等同于此前诊断程序的“找不到钥匙串”。本次没有因此自动重发。新增11756继续未知冻结，累计34396（11200＋11440＋11756），模型累计3/8；未知冻结不退款、不记作实耗。

原取消入口会打开确认框，Root最初把入口与暂停放在一批，未先观察确认框后的确认，点击未落盘，不能据此断言产品持久化缺陷。先正常CmdQ、自有进程0；限定清理重开先被自动审批拒绝，补齐新构造身份门槛与已停进程证据后获放行。新进程保持unverified而不自动推理，随后逐步完成全局暂停、代理关闭及任务取消确认；4任务全部取消，再正常CmdQ，自有Native/worker/CLI0，App退出码未知。Codex SDK本轮未启动，此结论来自操作序列和Native记录保持，未额外作Codex OS查询；飞书官方CLI的真实恢复/身份/窗口调用已单独计数。清理没有增加身份、恢复或模型次数。

19:09的结束快照中，单项读取许可、自动策略撤销及群暂停入口要求已验证身份；Root没有暗耗第19次身份，原19:10期限不延长，当时decision未伪记为revoked。全局暂停/off和进程退出已完成，但当时明确撤销尚未完成。3库33表、旧模型/任务/上下文/请求逐项保持；累计model3、tasks4、冻结34396；完整冷备79条目、6处权限收紧、两个固定vendor链接保留而不跟随。仅复制/哈希不透明文件字节，未请求API Keychain值。见[该结束截点](../../evidence/phase4/build12-real-preservation.json)和[B保存材料独立复核](upgrade/build12-real-acceptance-independent-review.md)，后续撤销另列。

19:38已用现有Settings“断开本机连接”补齐本地撤销。A先核该分支在erase=false时只停用/撤销policy、撤销当前账号的读取许可并保存本地断开，不删除登录、密钥、任务、上下文或记忆，也不调用身份、OAuth或SDK。实际唯一账号的7条grant全部revoked、policy停用/revoked且version仅加1，usage与34396冻结不变；3库33表只变client的policy/grants/requests/settings，新增请求仅connection.disconnect一条。其它表、历史行、完整账号绑定、Native配置及凭据引用完全保留；连接oauthState改为disconnected，原自有登录配置仍在，不是飞书服务端退出。全局暂停/off、4任务取消保持，再正常CmdQ、自有Native/worker/CLI0；完整新冷备79条目、6处权限收紧、2条链接保持字节一致。该步骤新增恢复/身份/OAuth/Codex/模型/外部写入均0。会话permission的paused字段未改，不把它记作群暂停通过。见[本地撤销证据](../../evidence/phase4/build12-local-revocation.json)及[A保存材料独立复核](native/build12-local-revocation-review.md)。

[钥匙串授权后单次增量方案](build12-keychain-approved-retry-plan.md)摘要 `5505fb04abc4f88e54d8514a2d8c31f8b01ce8d9c350d5070bb9c3c2abd597c4` 随后由本人明确批准。20:08完成同一已有本人绑定恢复，90项scope集合不变、缺失0、OAuth/新应用/Secret重置0。原策略和旧许可已撤销，20:11:21.915至20:11:22.553仅运行一个窗口，从20:11:00起点读取1页、0消息，baseline/history保持，checkpoint非递减。新策略在窗口完成80945ms后保存，保留同policyId、旧usage及34396冻结；累计模型5、单任务2、工具1、token65536、120秒、写入/跟进0、actions空，绑定已耗尽而尚有效的唯一读取许可。只新增一个owner_gui合成任务，其它4任务保持取消，没有后台读取余额。

发起前已提醒本人观察系统授权。20:18:55.651开始的唯一新模型尝试于20:19:55.712失败，60061ms，仍为 `model_auth_keychain_read`；完整用量未报告，保存 `known:false`、11769预留及固定诊断，memory_search/其它工具/第二回合/外部写入/Codex动作均0。新增11769全部未知冻结，34396历史冻结保留，总计46165（11200＋11440＋11756＋11769），累计模型4/8。没有因原第二回合未用而重试。本人补充提示文字 `app.vesivo.client.[hash]`；它符合 `SystemVault` 的service命名形态，但未提供实际hash、字段位置、请求程序名及按钮，不能据此确认具体条目或系统等待层。

精确诊断与源码顺序只能限定本次在HTTP发送前返回；系统凭据返回错误、凭据总期限到期及部分作业失败会折叠成同一句固定错误，60061ms不能独自证明超时或死锁，也不能证明实际进入OS读取。当前没有证据充分的新根因。见[本次源码解释（Native作者，非独立代码审）](native/build12-keychain-retry-source-review.md)。

结束时逐步观察并完成任务取消确认、全局暂停、关闭代理、群暂停、策略撤销及读取许可撤销；5任务全取消、全部8条grant已撤销。正常CmdQ后按本实例PID/worker进程组/安装路径核对自有Native/worker/CLI0，退出码未知，未作退出后AX查询。3库33表中21表精确相同，12表仅有本次预期变化；旧调用/任务/上下文/许可/请求/窗口/用量行前缀保持，Native7表精确相同，历史消息和记忆保留。新完整冷备79条、6处权限收紧、2条固定vendor链接未跟随且字节一致，未重新打开备份数据库。首次本地比较断言漏列revision及既有预算附加字段，已限定修正并保存原操作记录；清理时过宽AX过滤曾在私有工具输出显示缓存会话名称，公开文件排除这些名称，不声称全部历史输出已脱敏。见[本次完整记录](../../evidence/phase4/build12-keychain-retry.json)及[B非作者保存材料复核](upgrade/build12-keychain-retry-execution-review.md)。

B在保存材料复核时发现账本顶层部分摘要仍沿用上一代冻结分量、群暂停及连接/期限元数据；实际模型4、总冻结46165和运行数据库已经正确。Root先保存原账本完整字节，再把当前摘要统一为34396＋11769、四项冻结分量、群暂停、OAuth complete及最新20:35期限在最终退出时尚未到期；显式撤销已经完成，不依赖到期替代。更正只影响摘要，没有重置预算、改动运行数据或增加调用。

[build11实测记录](build11-installed-status.md)继续保留：Codex仍在managed_preferences_sync失败，未到授权/推理，build12没有新增检测或登录。当前飞书11/11、身份20/20，本次单次增量执行已失败并关闭；65536阈值不是重试许可，不改变宿主配置。两份已批准计划、原失败、此前撤销截点和所有代账本均保留。

剩余首发要求仍包括两模型真实工具往返、干净真实用户及分发来源、此前未配置 Vesivo 的首次连接、完整凭据与代表性0.3升级、无兼容固定 SDK 环境下的 API，以及完整生命周期和本人真实睡眠。最低15声明保留，15实测按本人决定移除。[当前矩阵](../../evidence/phase4/acceptance.json)保留运行失败与未运行项，不完成目标或 main 收口；没有 push/tag、上传、Release 或渠道切换。

本次实际调用始终使用原冻结包。后续固定阶段诊断的项目内改动另列，不作为本次已安装能力或成功证据，也不触发新的真实调用。
