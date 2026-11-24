# 第三阶段完成条件逐项审计

本审计以原阶段目标和用户最新指令为范围。唯一调整：本人明确“真实睡眠唤醒作为暂缓项不影响本阶段目标完成”。因此该实际子项保持 **not_run / 非阻塞暂缓**；不修改运行时sleep/wake保护，不豁免真实模型、三个场景、GUI、其他生命周期、工程或独立审查。当前产品代码/交付来源7640951，记录收口基线be72609；源码之后仅更新记录，没有重跑相同状态的工程检查。

## 原十项必要条件与拥有证据

|原条件|范围及拥有来源|核对结论|
|---|---|---|
|1 基础兼容|原154项有效基线、阶段字段/schema迁移及历史gate；最终源测试540/540；engineering.json保留原258截点，最新数见real-preparation-20261124.json|通过；不把历史测试数冒充最终数|
|2 工程与包|最终vue-tsc/Vite和locked offline unsigned arm64/min15构建；27资源/18 worker源/31文件精确清单及主/B静态0；最终随包Node/worker3/3|通过；子集不累加540，Rust80通过/1原忽略保留cded同源码来源|
|3 真实代理闭环|B实际follow-up工具结果回模型、真实peer新回执驱动完成；C实际peer新选时接续持久原任务；A正文工具结果回下一真实模型发送；统一ClientService/AgentRuntime/原生模型桥/账本|通过；不是固定脚本或模型自述|
|4 权限与预算|runtime、client-agent、agent-tools、native-model-runtime、wiki及freebusy回归；实际未归因自身消息接管、旧父回复拒绝、self完成ID拒绝、到期/分项用量满额停止|通过；source与授权未放宽，63418未知冻结不退款|
|5 可靠恢复|同库扫描/入队幂等、代次/取消屏障、写前/写后丢响应、unknown只读核对、并发、原子邀请子步与无重复回归；实际跨版本重启保留任务/计数/操作/墓碑及自有进程归属核对|通过；真实故障不主动制造。实际sleep/wake按本人最新指令非阻塞暂缓|
|6 任务/记忆/接管|原生真实创建/查看/修改/暂停/取消/恢复/本人完成、记忆来源/修正/收窄/删除、实际相关memory_search回模型、接管停止新动作；真实数据独占主核对|通过；旧B步骤因批准删除后缺恢复证据准确interrupted，父completed保留，不虚构正向恢复|
|7 三场景分别及双场所|A正文版本21→两讨论建议/准确原来源→唯一私聊普通parent-null消息严格回查；B到期唯一跟进→真实回执/模型完成；C原群真实选时→唯一事件/既定两人邀请/结果回查。相应同产品离线端到端覆盖|通过；A/C外部成功后本人GUI确认完成，0追加调用；不称邀请被接受|
|8 原生与视觉|真实无Vite/开发PATH启动、五页/定稿色系、任务/策略/审批/记忆、单实例/关闭常驻/恢复、本人菜单恢复49b、正常退出/重启/owner释放与764自有SDK0|通过当前必要范围；真实sleep/wake仍未运行、明确非阻塞；macOS15仅最低声明，实测27.2.1|
|9 隐私与记录|原生Keychain/非敏感配置及账号会话隔离，清正文/记忆墓碑不复活、unknown最少依据保留；公开JSON隐私gate、计数断言及独立记录审阅；真实正文/ID/凭据不入Git|通过；不宣称远端擦除或未知费用为实耗|
|10 独立审查|A/B交叉审运行时/原生/UI/主实现，各修复对应回归；B最终两个包静态0；C公开8文件0。此次范围与最终交接增量另作独立终审|通过；A完成条件/来源审计0阻塞，C14文件范围/最终交接独立终审0阻塞|

具体状态、来源类别和时间以[验收JSON](../../evidence/phase3/acceptance.json)及[最新真实记录JSON](../../evidence/phase3/real-preparation-20261124.json)顶层为准；原engineering/bundle/native-observations/local-codex JSON均为各自历史切片，保持原样。

## 覆盖源与复现命令

运行时与记忆拥有源为src/agent/database.mjs、runtime.mjs和schema.mjs；统一产品入口为src/client/service.mjs、agent-tools.mjs、native-model.mjs。原生模型/资源/生命周期拥有源为src-tauri/src/agent_model.rs、codex*.rs、model.rs、worker.rs、protocol.rs、lifecycle.rs、lib.rs。界面拥有源为client/。测试拥有目录是test/phase3/agent、integration、ui，且原test/phase2及一期目录一并保留。关键恢复/授权/三场景用例集中在runtime.test.mjs、client-agent.test.mjs、agent-tools.test.mjs、native-model-runtime.test.mjs；后续修复分别在task-update-step、task-budget、wait-result、wiki、freebusy和实际Vue-SFC用例中，未删除安全断言来凑通过。

完整测试/构建命令与包路径见[开发说明](development.md)。收尾只需三阶段结构/隐私及严格gate、git diff --check和集成树核对；代码/包未变，不重复SDK、平台或已通过全套。严格gate仍要求24个必要聚合案例、原生/真实模型/Feishu来源、p2p/group及独立0；没有修改gate脚本，也没有把sleep本身标passed。暂缓子项明确写在native生命周期聚合案例和独立deferred记录中。

## 交付及当前边界

产品包仍为原7640951已实际运行的交付与隔离副本，SHA/清单、数据/Keychain位置、使用与unknown恢复见[最终交接](local-codex-handoff.md)及[开发说明](development.md)。消息/工具/模型原件仅保留在项目私有目录；不导入旧阶段消息，不清共享登录，不变更宿主设置。最终状态全局暂停、代理关闭；三个任务完成、一个测试任务取消，记忆删除墓碑保留。

调用累计模型26/35（3固定+23业务）、工具18/35；setup30/30及固定3/3耗尽。业务已报告70180，私聊未知63418保留；私聊模型12/12和群工具10/10各自停止，共同余额不覆盖分项。后续收尾不新增模型/飞书调用。

真实sleep/wake保留为非阻塞未运行项；新用户/组织首次开通与完整服务矩阵仍另列。第四阶段正式签名、公证、安装/升级和分发验证未启动；本轮不合main、不push/tag、不发布、不部署。最终独立增量复核已0阻塞，调整后范围的严格gate已通过，且实现已显式no-ff合develop：`3205b1484812e51b7743d35ccb6ad70b0d56577b`。该提交实际双亲为`4300b6af0c403631126e0448bceea1e25f934e6c`与`aefac8f0480bb978178d7b30880167c99de19744`，树与后者完全相同。必要完成条件已达到，第三阶段完成；本次补记不改变产品或重新消耗真实调用。
