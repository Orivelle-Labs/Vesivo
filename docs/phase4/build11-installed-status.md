# build11 安装与本轮实测结果

2026-11-26。1.0.0/build11 已完成同证书签封、最终 DMG 独立检查、实际安装及本地数据保持验证。随后按原批准计划及 API 档位更正完成了既有飞书恢复、一窗读取和一次 API 生产尝试。**两种模型的工具往返验收仍未通过**；本轮已停止、正常退出，没有重试。

冻结源码 `8457df840b5483b4ed8786fa781dbbeb0e2900c5`，tree `8d3f9d5bf82756b0a5c4f6a3d912e9c505e6d2a1`。DMG `.local/phase4-self-signed/candidate-12/Vesivo-1.0.0-build11-arm64-self-signed.dmg`，SHA-256 `9374e866447ce8c48e21b620eb388a49718d717ffb1f6b2c4b17a9d829e3a4a4`；Native `2134fbd19df4c4ee5ff047227ef9e22773c1597d4f9fd61b100aff30982e3819`，manifest `a0931a4dc65a3c002812e9ed6a000e1a9c94619a0b6942b8b1a1dd59490e54a8`。

同一 Downloads 专用证书；私钥未进入 Git。临时签名链清理后严格复核通过，C 对最终 DMG 单次只读挂载检查四个签名、34 文件、16 目录、27 资源、18 worker 及 Guide/Notices，0 阻塞并确认卸载。仍未 Apple 公证，Gatekeeper exit3 拒绝，不代表默认保护首次安装已通过。见[签名](../../evidence/phase4/build11-code-signing.json)及[C 实物检查](ui/build11-artifact-independent-review.md)。

实际 build10→11 本地安装区间内，3 库 33 表仅 revision 变化，旧模型1、11200冻结、任务2及 Native 失败记录保留；API 配置仅观察安全保存元数据，未回读密钥。旧 App 与失败区间完整冷备保留。Root 负责实际 GUI/OS；A 独立核对保存材料及安装器，0 阻塞。该区间没有新连接或模型动作，后续实测另列。见[本地升级](../../evidence/phase4/build11-local-upgrade.json)及[A 保存材料审查](native/build11-installed-runtime-review.md)。

Codex：本轮最后一次文件检测及第2次新增登录已用。启动返回固定 `managed_preferences_sync` 类别，未进入认证窗、OAuth、核对或推理；自有 SDK 随后为0。新增文件检查3/3、登录2/3，核对及本人OAuth均0。分类确定了启动阶段，未证明具体哪个系统服务/策略导致同步失败。固定官方源码的 one-shot 与正常 stdio 都经过同一门槛；当前公开 CLI 没有保留全部管理拒绝而绕开此同步的替代入口。未更改沙箱、profile、机器策略或支持程序，未导入宿主配置。见[固定失败记录](../../evidence/phase4/build11-codex-managed-sync-failure.json)。

飞书：只恢复同一已保存连接，完整平台/租户/应用/本人/配置绑定及已有 scope 集合一致，新增 OAuth、创建应用及 Secret 重置均0。身份15用于恢复，身份16用于唯一近期增量窗；窗口于本地16:42:50.188开始、16:42:51.006完成，1页、0消息，原始 baseline/history 保留，checkpoint 非递减。该结果仍是既有本人恢复，不是新用户首次开通。见[恢复及读取](../../evidence/phase4/build11-feishu-real-restore.json)。

API：本人另批准[原档位更正正文](build11-api-effort-amendment.md) SHA-256 `fea57a3377a282cfc6cabf09e9fe85ca499bbf8e1b0257cb4019b23b16c9d6ec`，当前请求未指定 reasoning_effort，不能记作 low。窗口结束120828ms后才保存同策略，旧 usage/11200冻结保持，绑定已耗尽的1/1读取许可；累计模型3、单任务2、工具1、token阈值32768、120秒、动作列表空、写入/跟进0。只创建一个 owner_gui 合成任务。第1次生产模型尝试经过61519ms后失败，无回复及usage、工具0、第二回合0、外部写入0。该时长与桥接60000+1500ms截止相符，但没有记录计时器来源，不能断言 HTTP 已发出或远端超时，也没有命中“成功回复缺总用量”的真实分支。新增11440预留保持未知冻结，未退回、未计作实耗。见[API 失败](../../evidence/phase4/build11-api-real-attempt.json)。

结束前已先保存失败结果，再取消合成任务、全局暂停、关闭代理、撤销测试策略和全部读取许可、暂停受控群。正常 CmdQ 后 OS 查询自有 Native/worker/CLI/SDK 均0，App退出码未知，无退出后 AX。停止后的3库33表保留旧记录；累计模型2、任务3全部取消、记忆1、未知冻结22640（旧11200＋新11440）。完整冷备79条目、6处权限收紧、两个精确 vendor 链接保留而不跟随，文件字节和数据库内容相同。备份只复制/哈希不透明文件字节，不请求 API Keychain 值。见[结束保持](../../evidence/phase4/build11-real-preservation.json)及[B 保存材料独立审查](upgrade/build11-real-acceptance-independent-review.md)。B仅复核Root执行/捕获材料；旧API停止代码的实现独立性沿用C，未把作者审查记作非作者实现审查。

当前额度：飞书逻辑流程9/9、身份16/16；新增 Codex 文件检查3/3、登录2/3。模型累计2/8，原分配余额不授权在本次失败后重试；本执行已结束模型调用，不能借余下槽继续。归档仍有1次未用，ready配置不应归档。

剩余首发要求包括：两模型真实工具往返、干净真实用户/分发来源、此前未配置Vesivo的首次连接、完整凭据及代表性0.3升级、无兼容固定SDK环境下的API、完整生命周期及本人真实睡眠。最低15声明保留，15实测已按本人决定移除。[当前矩阵](../../evidence/phase4/acceptance.json)如实标记 API/Codex 失败，不完成目标或 main 收口；没有 push/tag、上传、Release 或渠道切换。
