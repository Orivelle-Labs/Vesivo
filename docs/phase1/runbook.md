# 可重复执行的第一阶段验证

在 `feature/vesivo-phase1-feishu` worktree 根目录运行。需要现有 Node 24+；没有 npm 运行依赖，不执行 npm install、全局安装、skills 安装或系统修改。此入口是开发验证工具，最终普通用户连接体验由第二阶段实现。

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

## 真实授权前的必要审批

真实环境尚未授权时，不执行 config init、auth login、identify、discover 或消息操作。首先审阅 `authorization-request.md`；由本人明确指定应用方案、批准项目外凭据写入和最小只读范围。不要在聊天中粘贴 Secret、token 或模型密钥，不通过注销或撤销既有凭据制造故障。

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
    "selectedChatIds": []
  }
}
```

`historyStartSec` 是本人允许的最早消息秒级时间戳，必须换为有界的实际值，不能照抄 0 读取全部历史。`selectedChatIds` 在本人选定测试会话并批准后才填写真实 ID。许可文件是授权记录，不是生成授权的方式。

完成专用应用配置与本人浏览器授权后：

```sh
node tools/phase1.mjs identify
```

结果只显示脱敏账号别名，稳定绑定写入 `.local/identified-binding.json`。本人确认租户、应用和账号后，将该对象复制到私有 profile 的 `binding` 字段，并把 `bindingKey(binding)` 写入 `readPermit.accountKey`，使只读许可同样绑定账号。每次真实入口重新核对身份；切换账号/租户/应用应新建配置实例和状态，不复用原游标或许可。

## 发现与限定读取

```sh
node tools/phase1.mjs discover
```

按 p2p 与 group 分别分页，不读取会话消息。私有 `.local/discovery.json` 保留选择所需名称及稳定 ID，终端仅输出脱敏会话别名、数量、页数和完整性。超过上限时完整性为 false，不能视为全量发现。

本人从私有发现结果选定一条私聊和一个群聊，确认有限历史窗口后建立 `.local/selection.json`：

```json
[
  {"chatId":"由本人选定的真实私聊ID","chatType":"p2p","historyStartSec":0},
  {"chatId":"由本人选定的真实群聊ID","chatType":"group","historyStartSec":0}
]
```

上述 0 同样必须替换为批准的实际最早时间。私有 profile 的许可也应列出这两个稳定 ID，然后运行：

```sh
node tools/phase1.mjs history
node tools/phase1.mjs poll --cycles 6 --interval-ms 10000
node tools/phase1.mjs status
```

首次历史是上下文基线，不产生待回复任务。轮询有界且可 Ctrl-C 停止，没有模型或自动回复。范围固定截止、重叠补读、完整分页、按消息 ID 去重；消息与游标原子提交。断网或分页失败不得前移。超出页数上限需缩小已批准的时间范围，不能略过中间消息。

10 秒是开发入口默认轮询间隔，不是已测得的飞书延迟或规模能力。真实运行应记录实际页数/请求/重试和新消息发现延迟，增量后终止再重启确认不重复。`listRequestCount` 仅计消息列表 API（含重试）；每次入口另有一笔本人 user_info 调用，CLI 内部刷新/probe、发送及回查不计入该字段，不能当作全部平台请求量。没有真实运行时数据必须保持未测量。

## 审阅发送方案后逐条执行

```sh
node tools/phase1.mjs send-plan
node tools/phase1.mjs send-dry-run
```

生成的私有计划固定账号、两个会话、四个逻辑操作和正文；每会话一次普通发送、一次对该普通发送结果的普通回复，`replyInThread=false`。dry-run 的回复父消息为明确的合成占位 ID，没有发送；实际回复只允许使用同一方案中已回查验证成功的普通发送 ID。

本人审阅显示的会话别名、正文、次数、回复关系及计划 digest 并批准后，才建立 `.local/send-approval.json`：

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
