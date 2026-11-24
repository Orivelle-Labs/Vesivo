# 第三阶段最终交接

完成后的简单验收见 [post-completion-review.md](post-completion-review.md)：当前540项离线回归、三阶段gate、原交付包及18份worker源码核对通过；本轮没有新增产品修改或真实账号/模型调用，sleep/wake暂缓仍保留原范围。

最新交付、真实场景、调用/冻结、数据与凭据位置、恢复方式和阶段边界见[本机Codex与阶段最终交接](local-codex-handoff.md)、[开发使用说明](development.md)及[逐项完成审计](completion-audit.md)。当前产品包source7640951，三个真实业务场景完成；本人明确将真实sleep/wake设为非阻塞暂缓项，保留not_run。本轮完成条件/记录增量独立复核0阻塞，调整后严格gate已通过，实现已按原约定no-ff合develop，实际SHA `3205b1484812e51b7743d35ccb6ad70b0d56577b`，合并树与已验收功能提交相同，第三阶段完成；不启动第四阶段。

以下完整保留初始API切片交接，旧产物/次数/未运行项及“develop无合并”均只适用于原时点。

## 初始API切片历史交接

### 第三阶段当前交接（未完成）

新增范围说明：以下产物/258项测试/26项Rust和代码审查记录属于6319456及之前的API切片。用户随后新增本机Codex接入，已在`feature/vesivo-local-codex`完成工程实现和必要离线/原生界面检查；当前交付与300项回归、新摘要及未运行项见[本机 Codex 交接](local-codex-handoff.md)，契约见[ADR 004](adr-002-local-codex.md)。原产物与私有材料保留，不把旧包/审查当成新增模式的直接证据。

2026-11-23：实现、工程检查、独立代码与包审查已推进至可审阅原生产物；真实模型、真实飞书三个场景、配置后GUI事务和菜单/睡眠辅助验收尚缺本轮许可/配置。目标保持进行中，不合develop，不把此交接称为阶段完成。

#### 实际分支与交付

- 原仓库Vesivo仍在干净develop `4300b6af0c403631126e0448bceea1e25f934e6c`；本轮基于当前源码建立，未reset到历史SHA。
- 总功能分支 `feature/vesivo-phase3-agent`；worktree `/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent`。
- A `feature/vesivo-phase3-runtime`，独立worktree同后缀，最终cfd4985；B `feature/vesivo-phase3-native`，最终原生实现7181cda；C `feature/vesivo-phase3-ui`，最终269fb49。所有旧工作树/私有材料和二阶段两个旧.app保留。
- 公共契约6ae7a00；产品接合3652ae4；用量与真实验收门槛1f7f04e；旧回归契约适配acac690。后续仅记录材料，不改变这次包中的产品代码。
- **develop合并SHA：无，必要真实项未达到。** 本轮没有合main、push、tag、正式签名/公证、发布或部署。

交付：`/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/deliverables/Vesivo.app`。

隔离验收副本：同worktree `.local/native-acceptance-app/Vesivo.app`；宿主环境只指向 `.local/native-acceptance` 和系统PATH。初包实际观察副本保存在 `.local/native-observed-initial/Vesivo.app`，不与最终摘要混用。默认交付副本没有测试环境；后续真实验收继续用隔离副本。

最终原生SHA256 `f50a0f0ea4d8f124ba9a8544e317d41d7d3a837450e981436ce666e437910280`；27资源清单SHA256 `748a18526805a447371adb62766e5f218c7f067cf467ef66005fb8b0a262a2f4`。18份worker与当前源一致，代码来源1f7f04e，acac690仅变测试/文档。实际arm64/macOS27.2.1，最低声明15，不声称实测15。

#### 已验证与尚未验证

|来源|实际结果|
|---|---|
|源树离线|258/258，失败/取消/跳过0：原一期91+二期63，加三阶段104；真实平台调用0|
|Rust/本机服务|26/26，含MemoryVault、固定回环HTTP、资源/进程/内部JSONL工具往返；不等于Keychain或实际LLM|
|前端/包|vue-tsc、Vite、locked offline release.app通过；27资源主/独立静态核对通过|
|随包代码|实际使用.app内Node和worker执行3/3 JSONL子进程回归，无开发PATH/源码依赖|
|三场景离线|同一实际ClientService→消息库/运行时→模型fixture→固定工具/账本；私聊/普通群均覆盖，文档来源/任务后续/日历邀请与恢复均成立|
|原生直接观察|初包五页、浅色及深色设置、暂停切换；最终包生产启动、深色任务页新文案、隐藏后再次打开成功、Cmd-Q退出；已记录父子PID/自有组不存在、owner锁移除|
|本轮真实账号/模型/凭据|均0，没有复用历史许可；没有模型GUI保存或Keychain操作；实际模型工具循环及飞书A/B/C均未运行|
|独立审查|A审B/主和最终包，B审A/C/主；发现问题已修复并对应复核，代码阻塞0；不代替真实验收|

仅支持OpenAI Chat Completions非流式tools路径；尚未声明任何具体真实模型服务已兼容。固定官方CLI保持1.0.100；实际新增docx正文/来源、本人主日历忙闲、建会/用户邀请尚未获真实调用许可，平台scope与实际响应仍须验收。接口不兼容、资料不足或scope不足都应停为待本人处理。

必要剩余项：实际所选模型参与三个真实场景；受控私聊与普通群均有原生执行链路；GUI任务/记忆/审批/接管真实操作；本人辅助菜单栏恢复、睡眠/唤醒和带活动收敛观察。具体提案见[真实验收计划](real-acceptance-plan.md)，各项状态见[evidence/phase3/acceptance.json](../../evidence/phase3/acceptance.json)。旧阶段三项条件性缺口没有被复制为本阶段豁免。

#### 运行、数据与恢复

构建/启动和GUI步骤见[development.md](development.md)；契约见[ADR](adr-001-agent-runtime.md)、[ownership/IPC](implementation-contract.md)、shared/ipc.ts/shared/agent.ts。任务/策略/事件/记忆/审批/模型与工具账本在client.sqlite schema2；账号消息/UUID在完整绑定分隔的messages.sqlite；native.sqlite schema3非敏感配置/指纹，密钥仅在专用Keychain。首次不导入旧私有数据库或消息给模型。

默认自主关闭，旧未来动作不继承；本人恢复绑定、审阅新策略并启用后才运行。撤销/暂停/接管/换号/睡眠/退出及数据维护屏障停止新动作。unknown先只读核对，不自动重发；无平台ID保持待本人处理，清正文后不重建原文。明确未派发的日历邀请可在重新核验后只续原子步骤，未知邀请不重试。记忆可本地修正/收窄/删除，不成为授权。

下一步仅在取得本轮具体许可/配置后执行已列真实计划，记录每项实际消耗并补证据；必要项和独立收据复核全部达到后再显式 `git merge --no-ff` 到develop。第四阶段正式签名公证/安装升级分发保持未启动。
