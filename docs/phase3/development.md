# 第三阶段构建与使用

状态：API和本机Codex工程已实现，完整第三阶段未完成。源JS320/320保留未变来源，默认Rust64通过/1忽略，该未改OS例保留另行1/1通过来源；生产构建/静态包通过。随包worker3/3是同一源套件子集的产物验证，不累加。0.3.0不是阶段完成声明。实际较早原生观察为macOS27.2.1/arm64，最低声明15，没有另外实测15。

最新核对计数、授权与缺口见[2026-11-24记录](real-preparation-20261124.md)。新增同运行期回收故障隔离，保留v4安装标识guard、两项ToolsV2投影及历史/远程环境隔离。当前产品源码3a4bcd6，交付`.local/deliverables-codex-reap-quarantine/Vesivo.app`，验收副本`.local/native-codex-quarantine-acceptance-app/Vesivo.app`，本轮数据`.local/real-acceptance-20261124/client`。后台已完成私聊/普通群各一窗空基线；新GUI尚未启动，模型仍未配置。早期包及失败账本均保留，各自摘要不混用。

## 复现

沿用项目内固定依赖、Node24.18.0、官方CLI1.0.100及已安装CLT；本轮只复制项目内纯构建缓存，没有安装全局依赖、接受Xcode协议、改源或改系统设置。缺SDK/依赖时先由本人准备。新环境的项目内npm准备可用 `npm ci --registry=https://registry.npmmirror.com --cache=.local/npm-cache --no-audit --no-fund`，不改变全局源。

```sh
node --test test/cli/*.test.js test/state/*.test.js test/validation/*.test.mjs test/phase2/*.test.mjs test/phase3/agent/*.test.mjs test/phase3/integration/*.test.mjs test/phase3/ui/*.test.mjs
node tools/acceptance.mjs --gate
node tools/phase2/acceptance.mjs --gate
npm run assets:prepare
DEVELOPER_DIR=/Library/Developer/CommandLineTools CARGO_HOME="$PWD/.local/cargo-home" CARGO_TARGET_DIR="$PWD/.local/target" cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib
DEVELOPER_DIR=/Library/Developer/CommandLineTools CARGO_HOME="$PWD/.local/cargo-home" CARGO_TARGET_DIR="$PWD/.local/target" npm run tauri -- build --bundles app --no-sign --ci -- --locked --offline
node tools/phase3/acceptance-bundle.mjs .local/deliverables-codex-reap-quarantine/Vesivo.app
node tools/phase3/acceptance.mjs --check
```

Tauri构建自己执行vue-tsc及生产前端构建，不需先重复一次。构建输出 `.local/target/release/bundle/macos/Vesivo.app`；当前交付、验收副本及隔离数据路径如上。旧API及Codex切片产物均保留。改变worker后必须先重新准备资产再构建。phase3 manifest schema2明确phase3，按 `config/phase3-assets.json` 只带18份经审阅源文件/固定工具，合计27项资源。原生嵌入摘要并拒额外文件、篡改、路径逃逸或symlink；phase2的schema1禁写/SendService排除和历史篡改测试保留。

默认Rust检查中的OS沙箱例明确忽略，因为外层工具沙箱不支持再施加该profile。v4这一例已在工具沙箱外、仅用项目内合成目录另行通过；不能把分开运行写成默认65项全过或累加成66项。三个worker用例以包内Node运行 `test/phase2/worker-process.test.mjs`，环境 `VESIVO_TEST_PRODUCT_ROOT` 指向包内 `Contents/Resources/resources/worker` 且PATH仅`/usr/bin:/bin`；最终仅变更原生，资源与前一583025c包逐字一致，保留其产物3/3来源，不重复跑未变worker。

第三阶段gate的 `--check` 验结构/隐私；`--gate` 还要求真实模型、每个真实场景、原生交互/生命周期、p2p与普通群及独立审查。当前 `--gate` 应失败；这不是构建故障。历史两个gate通过只说明其冻结证据仍有效，不代表三阶段真实验收已完成。

## 在GUI中使用

从项目内原生验收副本打开，不启动Vite；其宿主环境仅指定隔离数据目录及系统PATH，不重定义HOME。交付副本没有测试环境。普通用户最终无需Node/npm/源码/终端；签名公证及正式安装/升级归第四阶段。

先连接并本人确认账号，主动发现支持的私聊/普通群，选择会话及有限读取grant。新增工具通过明确的能力选择申请最小scope，不从保存策略自动申请；组织审批及官方授权由本人完成。旧动作勾选不是新增执行授权。

模型可选API或本机Codex。API保存地址/模型/密钥；本机Codex先只检测程序，再经本人明确同意核对既有ChatGPT登录、配置/全局指令与可用模型，接受列明的指令来源后保存。不输入API Key、不复制token，重启需重新核对；当前只支持经审阅的精确版本与固定安装路径，兼容条件见[ADR 004](adr-002-local-codex.md)。保存与切换页签均不推理，最小测试另行确认。本机接入仍发送必要内容到其服务。

配置后再审阅会话策略：动作、准确docx链接及独立披露名单、本人主日历稳定ID/参会人、模型上下文传输、期限和累计预算。首版最多10份docx/20位用户参会人；只读本人主日历忙闲，拒共享日历、群参会人、会议室或猜测ID。另启用自主代理并恢复全局活动，才会依当前有效许可持续调度。

概览输入框/任务页创建的是持久任务。第三方愿望要本人具体确认才成为本人承诺；时间到达只跟进，不表示完成。本人承诺只有实际后续交付依据或本人GUI确认才完成，发送催办不是交付。模型最终文字不替代已核验的外部结果。

任务页查看步骤、来源和真实读回依据，可修改、暂停、取消、重新核验或本人确认完成。记忆页分页查看/修正/删除与收窄引用；第三方记忆保持来源和信任级别，不能改权限。已存记忆的本地修正/删除不依赖飞书在线；新增来源/引用仍要有效选择。

任务、会话接管、全局暂停、失效、睡眠或退出均阻止新动作；维护屏障阻止数据清理等待期间另行启动。接管后仅本人明确继续才放回代理。未归因自身消息保守暂停，不声称识别了本人手工发言。模型配置指纹变化使旧策略失效；保存新配置不启动推理。

## 账本与恢复

`client.sqlite` schema2保存产品状态及agent_任务/步骤/策略/事件/模型调用/记忆/审批/工具账本；账号库仍在 `accounts/<完整绑定摘要>/messages.sqlite`，保留旧消息/游标/UUID/unknown。`native.sqlite` schema4兼容升级旧API配置，保存活动接入方式、非敏感模型配置/代次/收据与Codex绑定摘要。API密钥只在以本实例规范路径摘要派生的Vesivo专用Keychain service，Codex活动时保留非活动API密钥；删除模型配置才删除本应用全部模型设置/密钥，保留Codex原登录。官方CLI/Codex已有共享凭据并非项目隔离，不能默认logout/revoke。

启动不主动核对身份或请求模型/飞书。本人恢复原身份后，仅按已有仍有效的策略和余额有界恢复。消息入库后通过持久扫描+事件幂等补入任务，故障不丢已提交消息；基线/重复/系统/代理回流不成为自动任务。连续消息接续同一事项；消息逻辑操作按任务/实际新消息或跟进代次固定，重规划改措辞不能重发同一步。

结果未知时在任务页选择“核对已有结果”，只读核对已知收据，不重新发送或建会。发送仍分accepted/verified；无平台ID不会按相似正文猜认领，保持unknown供本人处理。日历独立记录事件创建与邀请；仅精确读回事件、确认邀请明确未派发且当前授权仍有效时，恢复原邀请子步骤。已派发但结果未知的邀请不重试；清正文后只可按保留摘要/路由维度核对，不恢复正文或写入。

删除本机正文会先全局暂停，清消息、任务计划/草稿、模型缓存、工具结果、记忆及索引副本，保留最少ID/摘要/去重/游标/unknown依据。继续需本人明确恢复，不增加许可或退还额度。彻底清除另删除本机账号/账本/本应用凭据，保留无敏感信息的请求墓碑；不等于平台撤权或撤回第三方已存内容。

请求/工具/写入先预留，失败取消不退款。已知usage和缺失/中断usage分别显示；矛盾总量或非法分项在工具前失败。API保留原输出token限制与预留；Codex先冻结剩余额度，按真实usage释放冻结，其token设定是下一轮停止阈值、单轮可超，无usage保留冻结并待本人。冻结不称实耗，不虚构货币费用。本机输入/工具schema/接收输出有字节上限，另有回合、时长、工具及写入上限，不回退shell或任意API。

若提示Codex进程未能确认安全结束，本次Vesivo运行期会停用该接入；重新核对、保存或只关闭窗口不能恢复。须完全退出Vesivo再重新打开，并按原许可重新核对。已提交结果不能追溯撤回；本轮仅做合成故障验证，没有制造真实SDK回收失败。
