# 可重复执行的第一阶段验证

> 第一阶段接入验收已通过：28/28必要项、90/90工程用例、最终独立审查与严格gate均通过。本人批准的4条已单次verified，6次get及新两窗已结束，无unknown/重发。许可现已关闭，后续不得重放；真实/模拟与测量限制见 [最终交接](final-handoff.md)。显式develop合并记录以Git历史和会话交接为准，不进入第二阶段。

在 `feature/vesivo-phase1-feishu` worktree 根目录运行。需要现有 Node 24+；没有 npm 运行依赖，不执行 npm install、全局安装、skills 安装或系统修改。此入口是开发验证工具，最终普通用户连接体验由第二阶段实现。

当前实际状态详见本轮状态文档：新目标六窗口只读已经结束，此前部分OAuth缺项后，审批已生效且新本人补授权完成，目标scope已核对具备。本批4条已获精确批准并执行结束，额外发送未获准。以下真实命令是复用说明，不授予追加读取或发送许可。

## 离线准备

按 `cli-capabilities.md` 与 `config/cli-lock.json` 将锁定版本官方 arm64 二进制放入 `.local/cli/lark-cli`。不得用 latest 安装。所有 `.local/` 内容不提交。

在新的 worktree 内可按固定来源获取（只写项目内）：

```sh
mkdir -p .local/cli
chmod 700 .local .local/cli
curl -fL --max-time 60 -o .local/cli/lark-cli.tar.gz https://github.com/larksuite/cli/releases/download/v1.0.100/lark-cli-1.0.100-darwin-arm64.tar.gz
printf '%s  %s\n' 'd068a27f608335016a8a7fb1b3cd1fccfb96bda92075a027e2bf1c4c23134e30' '.local/cli/lark-cli.tar.gz' | shasum -a256 -c -
tar -xzf .local/cli/lark-cli.tar.gz -C .local/cli lark-cli
chmod 700 .local/cli/lark-cli
```

校验失败应停止，不执行二进制；解压后的二进制仍由 `verify` 核对另一条 SHA-256。镜像只用于版本发现，执行资产来自固定官方发行，不运行 npm postinstall。

```sh
node tools/phase1.mjs init-private
node tools/phase1.mjs verify
node --test test/cli/*.test.js test/state/*.test.js test/validation/*.test.mjs
node tools/acceptance.mjs --check
node tools/acceptance.mjs --gate
```

`init-private` 不覆盖既有配置，不授予真实权限。`verify` 只核对二进制 SHA-256、版本和归档设计；无真实账号授权动作。`--check` 验证证据格式；`--gate` 在真实必要项未完成时必须失败。

本次受限开发环境中，普通执行沙箱曾阻止 CLI 写入本人已经批准的 Application Support 目录；真实配置、授权与可能续期的命令必须使用获准的实际外部写入执行权限。目录环境变量不提供 OS 权限。远程创建结果返回后落盘失败时，先核对现有应用并通过 `--app-secret-stdin` 恢复，不能反复 `--new`；不要按错误提示改用明文引用、降级钥匙串或重设 HOME。当前故障已复用同一应用恢复，私有 Secret 交接文件已清理，正常加密凭据保留。

## 真实授权前的必要审批

真实环境尚未授权时，不执行 config init、auth login、identify、discover 或消息操作。首先审阅 `authorization-request.md`，核实官方本人登录路径与研发技术凭据配置；项目外写入和最小只读范围需本人明确批准。应用凭据仅服务于 API/OAuth，不构成应用/机器人交互产品，不预设普通用户手工建应用。不要在聊天中粘贴 Secret、token 或模型密钥，不通过注销或撤销既有凭据制造故障。创建流程被本人纠正并停止后，不得因旧授权记录而自动重启。

`.local/profile.json` 中真实只读许可结构为：

```json
{
  "readPermit": {
    "approvedBy": "user",
    "authorizationRef": "对应本人明确授权的记录",
    "approvedAt": "ISO-8601",
    "accountKey": "本人确认binding后的完整账号键；首次identify前可为null",
    "allowKeychainWrites": true,
    "allowTokenRefresh": true,
    "allowIdentityRead": true,
    "allowChatDiscovery": true,
    "historyStartSec": 0,
    "selectedChatIds": [],
    "maxPollCycles": 6,
    "minPollIntervalMs": 10000,
    "maxMessagesPerChatPerCycle": 200
  }
}
```

`historyStartSec` 是本人允许的最早消息秒级时间戳，必须换为有界的实际值，不能照抄 0 读取全部历史。`selectedChatIds` 在本人选定测试会话并批准后才填写真实 ID。许可文件是授权记录，不是生成授权的方式。

三个限额字段是消息入口必需的正安全整数，由明确获准的范围填写。当前读取固定每页 20、最多 10 页，因此单窗口可读条数上界为 200；`maxPollCycles` 限制单次调用的轮数，`minPollIntervalMs` 限制轮间等待。本人批准的累计窗口/跨命令间隔目前由执行者另记并协调，未做持久累计配额；不能重复运行同一命令来延长许可。

完成已确认的 CLI 技术配置与本人浏览器授权后（研发验证入口）：

```sh
node tools/phase1.mjs identify
```

结果只显示脱敏账号别名，稳定绑定写入 `.local/identified-binding.json`。本人确认租户、应用和账号后，将该对象复制到私有 profile 的 `binding` 字段，并把 `bindingKey(binding)` 写入 `readPermit.accountKey`，使只读许可同样绑定账号。每次真实入口重新核对身份；切换账号/租户/应用应新建配置实例和状态，不复用原游标或许可。

## 发现与限定读取

```sh
node tools/phase1.mjs discover
```

按 p2p 与 group 分别分页，不读取会话消息。私有 `.local/discovery.json` 保留选择所需名称及稳定 ID，终端仅输出脱敏会话别名、数量、页数和完整性。超过上限时完整性为 false，不能视为全量发现。

返回记录还保留实际 `chatMode` 与私聊目标类型/稳定 ID；终端仅显示模式和目标类型，不显示真实目标 ID。本阶段后续测试仅选择明确的本人对用户私聊与普通群；未知模式、话题群、机器人私聊或缺少稳定用户目标元数据不能被选择配置中的标签覆盖。

本人从私有发现结果选定一条私聊和一个群聊，确认有限历史窗口后建立 `.local/selection.json`：

```json
[
  {"chatId":"由本人选定的真实私聊ID","chatType":"p2p","historyStartSec":0},
  {"chatId":"由本人选定的真实群聊ID","chatType":"group","historyStartSec":0}
]
```

上述 0 同样必须替换为批准的实际最早时间。私有 profile 的许可也应列出这两个稳定 ID。以下仅演示另一次已获足够累计额度后的顺序；失败恢复同样要记录窗口预算，不能照命令表无限重试：

```sh
node tools/phase1.mjs history
node tools/phase1.mjs poll --cycles 3 --interval-ms 10000
node tools/phase1.mjs status
```

首次历史是上下文基线，不产生待回复任务。轮询有界且可 Ctrl-C 停止，没有模型或自动回复。范围固定截止、重叠补读、完整分页、按消息 ID 去重；消息与游标原子提交。断网或分页失败不得前移。超出页数上限需缩小已批准的时间范围，不能略过中间消息。

10 秒是开发入口默认轮询等待，不是消息发现延迟。累计额度内如需干净新进程续读，可停止后另运行一次 `poll --cycles 1 --interval-ms 10000`；跨命令也保留本人要求的间隔。真实运行应记录页数/请求/重试和新消息发现延迟；没有新增消息就没有延迟样本，不能通过新消息验收。`listRequestCount` 仅计消息列表 API（含重试）；每次入口另有一笔本人 user_info 调用，CLI 内部刷新/probe、发送及回查不计入该字段，不能当作全部平台请求量。

本次实际连续三轮为两会话、27,057 ms、6 次消息列表请求，同会话起始间隔约 12.3 秒；全部历史/诊断/续读合计 19 次列表请求，观察新增 0。两会话累计六窗口已经结束，具体拆分见 `evidence/phase1/message-read.json`。当前没有继续运行的额度。

## 审阅发送方案后逐条执行

11-21旧目标的精确四条方案（digest前缀 `d32b9f11`）已拒绝并归档停用。11-23本人已允许申请send-as-user，但没有批准新目标的消息发送。已保留提案和 dry-run，无批准文件、无真实发送。本节是未来明确恢复并获精确授权后的操作说明，当前不执行消息写入，也不反复启动同一待审申请。

```sh
node tools/phase1.mjs send-plan
node tools/phase1.mjs send-dry-run
```

生成的私有计划固定账号、两个会话、四个逻辑操作和正文；每会话一次普通发送、一次对该普通发送结果的普通回复，`replyInThread=false`。dry-run 的回复父消息为明确的合成占位 ID，没有发送；实际回复只允许使用同一方案中已回查验证成功的普通发送 ID。

在未来本人明确恢复且另已审阅会话、正文、次数、回复关系与 digest 并批准后，才建立 `.local/send-approval.json`；必须绑定原账号并确认实际 scope 已满足。平台权限不替代本人操作许可。批准文件结构为：

```json
{
  "approvalId": "该次本人发送许可唯一标识",
  "approvedBy": "user",
  "approvedAt": "ISO-8601",
  "planDigest": "本人审阅的精确计划SHA-256"
}
```

每次只调度一个已批准操作：

```sh
node tools/phase1.mjs send-execute --operation 已批准的逻辑操作ID
node tools/phase1.mjs reconcile --operation 已批准的逻辑操作ID
```

写入前持久化发送记录。响应接受后回查真实消息 ID，核对会话、本人 sender、正文与普通回复的 parentId。rootId/threadId 保留在标准消息中，目前不用于话题位置验收。平台接受/回查可见不代表对方收到或已读。unknown 不自动重发；没有平台消息 ID 时仅保持待核对，人工提供候选 ID 的入口以发送服务契约为准。不要以相同正文自动认领一条消息。

## 证据、隐私与关闭

原始账号映射、消息、数据库、许可与发送方案都留在不跟踪的 `.local/`，文件权限尽量为目录 0700、文件 0600。提交证据使用稳定脱敏别名，不能包含原文、凭据、真实联系人或聊天 ID。

将真实运行摘要与必要证据归档后，由主 agent 更新 `evidence/phase1/acceptance.json`，每项标明模拟、dry-run、真实只读或真实写入。必须实际跑过才记录 passed。独立审查与全部门槛通过后显式合并 develop；不推送、不打 tag、不进 main/第二阶段。

不运行 `auth logout` 清理。项目配置目录可留存或由本人决定删除；系统钥匙串和项目外凭据的清理需要另行明确授权，因为可能关联其他工作区。
