# Vesivo 第二阶段交接

完成后的简单验收及R2-11并发发现取消修复见 [post-completion-review.md](post-completion-review.md)：当前离线回归154/154，另有重建补丁包及包内worker验证。下文58项、原包摘要及原生/账号记录保持原阶段历史来源，不代表本轮重跑真实验收。

状态：第二阶段已完成并显式合并 develop。17项必要验收通过，独立审查阻塞项0。必要验收总表见 `evidence/phase2/acceptance.json`；3项条件性验证保持未运行，不计作通过。

## 工程与提交

仓库 `/Users/morton.li/Information Technology/Development/sub2api/Vesivo`，本轮实际基线为 `1b4ac844b608d5507c04f561cb580a89b6efc4b8`，包含一期及 R15；没有重置到提示词中的历史 SHA。

|角色|功能分支|保留 worktree|最终实现/审阅提交|
|---|---|---|---|
|主|`feature/vesivo-phase2-client`|`../.worktrees/vesivo-phase2-client`|最终应用来源 `3d46d4eb42d0ef4f5219a98741dbd2c85fb9e11a`；连接分类/恢复提示修复 `7175f1e`、`5f407da`|
|A 界面|`feature/vesivo-phase2-ui`|`../.worktrees/vesivo-phase2-ui`|`45126ee6f7c0182845f81f4d64389ae7299e2b6d`|
|B 原生|`feature/vesivo-phase2-native`|`../.worktrees/vesivo-phase2-native`|`050354ac5e446ad6013f7f3251308f43349ec85e`|
|C 验收/独立审查|`feature/vesivo-phase2-acceptance`|`../.worktrees/vesivo-phase2-acceptance`|`1cf5de025b50b270b7064f36f7c079d68aeae509`，最终公开证据复核见审查记录|

四个角色从 ADR/公共 IPC 基线 `0c0c0af` 开始，在独立分支/worktree 实际并行，主显式 `merge --no-ff` 集成。主实现与 C 测试互相审阅；C 自己的脚本不算独立自审。最后两处连接状态文案的 UI 文件由 A 明确移交主修改。现有一期 worktree 和私有材料保留。

develop 实现合并：`b3f76fab5098141f6e2a8893e3591eb7f785e64c`，采用 `--no-ff`，父提交为原 develop `1b4ac844b608d5507c04f561cb580a89b6efc4b8` 与验收/交接提交 `b9680f352f98f55af3488e93094518b1720298f5`。本合并 SHA 的补记随后以原功能分支的纯文档提交再次显式合并，未改变已验收代码或应用产物。本轮不合 main、不推送、不打 tag、不发布，不进入第三阶段。

## 可运行产物

- 交付：`/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase2-client/.local/deliverables/Vesivo.app`。
- 独立验收副本：`/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase2-client/.local/native-acceptance-app/Vesivo.app`；数据只在本轮项目 `.local/native-acceptance`。该副本仅以 Info.plist 宿主环境指定数据目录及 `/usr/bin:/bin` PATH。交付副本没有这些开发路径；原生可执行文件与运行资产摘要相同。
- arm64，最低声明 macOS15.0，实际 GUI/Keychain/菜单栏/睡眠环境为 Apple Silicon、macOS27.2.1。没有声称在 macOS15 上另外实测。
- 最终原生程序 SHA-256：`d55155e51649949b62662b71cb5ae6e4fb8ecd997c5a9d44125bf4cf6760e166`；19 个运行资产清单 SHA-256：`25b86f892c5879c0b6f5a22e2c7e2342ef54917e66c95f29059f8e9080f3b2ee`。主和 C 独立检查均通过，详见 `evidence/phase2/bundle.json`、`independent-bundle.json`。

真实启动使用系统应用启动机制，从 `.app` 读取生产前端、随包 Node 与 CLI；没有启动 Vite，不依赖工作树 JS、系统 Node/CLI/npm 或开发 PATH。受限 shell 直接执行 GUI 曾退出134，未计作启动成功。签名、公证、安装器与分发仍属于第四阶段；当前为 `--no-sign` 的本机阶段二产物。

复现命令、项目内镜像/cache、CLT 环境和使用步骤见 `development.md`。Tauri 的 beforeBuildCommand 已执行类型与前端生产构建；不必先重复构建一次前端。没有接受 Xcode 协议、安装全局依赖、修改全局源或安全策略。

## 实现边界

采用唯一运行方案：Tauri2/Rust 原生宿主管理固定随包 Node24.18.0 和官方飞书 CLI1.0.100，产品 worker 直接复用一期真实 `FeishuCli`、`StateStore` 与 `MessagePoller`。版本、官方资产 URL、归档与二进制摘要在两份 `config/*-lock.json`，准备脚本在 `tools/phase2/prepare-assets.mjs`，许可证随包。原生程序编入资源清单，逐项校验，拒绝符号链接/遍历/缺失，不回退 PATH。

五个页面、浅深色和连接引导沿用定稿结构、184px 侧栏、54px 顶栏、字体密度、卡片及墨蓝 token。生产无联系人/消息/任务/记忆 mock；未启用代理闭环。13 张真实截图的原始 JPEG 未修改，采集画布2496×1800、实际内容位于左上1248×900，剩余是工具留边；不声称2倍密度或像素级完全一致。系统共享提示紫色不属于产品配色，见截图 manifest 和 C 审查。

连接将资源、配置、OAuth、身份、scope/续期依据、本机本人许可与读就绪分别保存。固定官方图形注册流程先把准备结果存原生 Keychain，失败恢复同一 attempt，不自动重建应用或重置 Secret。no-wait、裸 completion、部分 scope/退出3、取消/迟到回调、重启/换号有离线解析及实际 ClientService/Provisioner 替身集成回归。组织审批不能绕过；通用权限受限、缺 scope、安全验证、DPoP、本人拒绝、网络和到期分别解释，不从 permission 推断组织已阻止。

类型化产品 IPC、持久 requestId、CAS revision 与 session/attempt 在后端执行。前端不能提交任意命令、路径或 argv；外部消息与模型没有修改许可的通路。未来动作选择和代回复标识会持久化；第二阶段没有发送产品方法，包中不含 SendService，不能通过界面绕过启用真实写入。

发现列表不读取消息。只有后端验证过的本人用户私聊/普通群可以选择；未知/机器人/话题类型禁选。有限读取在完整账号绑定、会话、最早时间、期限、间隔、窗口/消息条数/消息分页调用上限内运行。窗口前事务预留，消息分页调用及本应用重试计数；身份核验及官方CLI内部凭据/网络交互不在该计数内，不是全部HTTP流量上限。失败/取消/崩溃不返还已用额度，失败不推进游标，重启/唤醒不新批准。未实现自动持续调度。

模型只声明 OpenAI Chat Completions 兼容路径。GUI 保存/修改/删除，原生 Keychain 保存密钥，重开仅返回已配置状态。保存不请求模型；主动测试只发送固定 `Reply OK.`、max_tokens1，不带聊天内容、不跟随重定向。其他厂商协议、完整工具调用与模型推理循环没有声明已兼容。

## 最少验收与调用范围

|类别|实际结果/记录|
|---|---|
|一期离线/严格证据 gate|91/91；gate通过；不篡改历史一期证据|
|第二阶段离线总回归|58/58，失败/取消/跳过均0；含实际 ClientService/Provisioner 替身集成及3项JSONL worker子进程测试，也含解析、数据库和验收脚本；`offline-run.json`记录源码摘要与干净状态|
|Rust必要检查|编译和11/11相关测试通过，含真实自有进程组及本机HTTP替身；不把memory vault说成Keychain|
|前端/最终打包|vue-tsc、Vite、locked release .app通过；包完整性独立检查通过|
|真实原生/Keychain/本机模型|GUI模型保存、修改、重启后复用已存密钥、显式测试2次、删除；最后专用Keychain服务无测试项。见`model-session.json`|
|真实飞书|只恢复既有配置引用、核对身份及分页发现元数据；具体最终消耗另见`feishu-session.json`。不导入一期工作数据库或私有原文|
|生命周期/数据/视觉|直接观察与用户协助的部分分别标明；见`native-lifecycle.json`及截图，不以静态代码替代|
|独立审查|R2-01至R2-10关闭；C审 A/B/主，主复核C测试/脚本/证据，见`review.md`|

本人新许可为身份核对最多4次、私聊/普通群发现各最多10页，允许正常官方凭据续期；实际使用4/4次身份核对、私聊/普通群各1/10页，各50条元数据且两列表均未取完。专用 Keychain 仅合成数据和本机 HTTP 替身，GUI本机模型固定请求2次且服务已停止、专用测试密钥已删除。消息读取/发送、首次创建、logout/revoke、真实远程模型均没有本轮调用。官方 CLI 内部续期流量未独立抓包，身份产品操作次数不能当作所有平台 HTTP 请求数。本轮验收已停止，4次身份核验额度用完，不自动消耗未使用的发现页数；后续验收不能把本记录当作新授权。

三个条件性项始终为未运行：无新消息读取许可、本人明确推迟真实远程模型、未验证全新用户/组织开通。详见 `acceptance.md` 固定 scope 记录。它们不豁免必要的原生、既有真实 GUI 连接、后端权限、数据管理或独立审查，也不允许把已知实现故障藏入缺口。

## 数据、凭据与恢复

默认目录 `~/Library/Application Support/Vesivo`；本轮实际使用项目内独立目录。`client.sqlite` schema1 保存连接/设置/发现/许可/配额/运行/幂等收据，`native.sqlite` schema2 保存模型非敏感配置与凭据记录；账号消息/游标/操作复用一期 SQLite 并以完整绑定分隔。首次启动不导入一期 `.local/`。

模型密钥和新连接准备结果只存 Vesivo 自有 `app.vesivo.client.<规范数据路径摘要前24位>` 服务。官方 CLI 的 lark-cli/keysigner Keychain 及共享加密目录仍可能跨配置使用，不能宣传完全项目隔离。本轮没有退出或撤销这些共享凭据。

删除正文会移除消息和操作/授权/收据中的原文，保留最少摘要、ID、游标、UUID与状态用于去重/unknown核对，重叠补读不恢复正文。普通清配置保留已说明的消息/操作和CLI引用；彻底清除停止活动并删除本应用配置、正文、账号、游标、许可、运行账本和自有凭据。仅保留无账号/正文/密钥的幂等墓碑与单调版本，防止旧请求误删后来的新配置。两者均不等于平台logout/revoke。

普通日志/公开材料不保存密钥、token、设备码、一次性授权URL、原始stdout/stderr、真实联系人或聊天正文。实际账号的最少验收材料在未跟踪、限权的本轮 `.local/`。最初工具误启默认实例产生的空默认目录，已核对0账号/0模型、退出并获本人单独许可后删除；没有拿它作为隔离验收结果。后续 Finder 定位时一次粘贴误落桌面，已立即用系统撤销并经 AX 确认新增项消失。

## 第三、四阶段入口与限制

本轮真实既有身份恢复和 Finder 重复打开在 `aab33ba` 产物完成，随后仅修复成功后旧原因未清除的 R2-10；修复经全/部分 scope 的实际 ClientService 集成回归与 C 独立复核。R2-10后的 `76560a1` 及最终仅澄清额度文案的 `3d46d4e` 产物另实际启动/退出、核对原绑定/100条元数据/偏好并证明未增加账号请求；没有追加第5次真实身份核对。Rust生命周期与worker未变，前端仅澄清消息分页计数文案、布局与控制流保持，最终父子进程及自有进程组均已回收。完整来源和证据类别在原生/飞书收据中分别记录。

第三阶段可复用 `shared/ipc.ts`、`src/client/service.mjs` 的完整绑定/许可/额度、一期消息来源与unknown契约、原生模型服务和SQLite迁移。新增自主动作仍须单独设计后端授权，不可把本阶段保存的未来动作直接当作发送批准。任务、长期记忆、人工接管、文档检索与来源回复、承诺跟进、多轮会议协调及日程邀请尚未实现。

保持一期限制：按创建时间补读，不完整追踪编辑/撤回或展开全部话题；post/image仅元数据；self_unattributed不证明本人手动接管；UUID去重窗口一小时，unknown先核对不自动重发；不承诺实时、固定延迟、大规模性能或永久免登录。

第四阶段负责正式签名、公证、安装/升级/分发，以及新增组织/新用户和实际服务矩阵。当前任务到第二阶段客户端基础停止。
