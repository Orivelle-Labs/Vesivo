# 工程检查点：真实验收待本人授权

本阶段未完成。目标保持 active，没有合并 develop，没有 push、tag、main 合并或发布，没有进入第二阶段。

## 实现与协作

主功能分支 `feature/vesivo-phase1-feishu`，worktree：

`/Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase1-feishu`

主 agent 与 3 个子 agent 实际使用独立功能分支/worktree 并行实现；子分支已经显式集成进主功能分支：

|职责|分支|子 agent 提交|
|---|---|---|
|CLI、身份与官方能力核查|feature/vesivo-phase1-cli|14a82d7、faf92ed、861799a、af307c3|
|SQLite、增量与发送恢复|feature/vesivo-phase1-state|0c84e2a、c294c33、39bbab8、1cbe09e|
|夹具、证据门槛、独立审查|feature/vesivo-phase1-validation|6037031、3b12ed1、fc52b16|

`5779173` 是独立审查集成提交。随后只有注释、运行说明与脱敏证据收尾；最终检查点提交由 Git 日志给出，避免自引用提交号。现场核对 develop/main 均仍为 `69d0ec4a7a0497c2991d2905c489057f844a193b`，主工作区干净。原设计预览 worktree 保留，原文件未修改或删除。

复用接口为 `FeishuCli`、`StateStore`、`MessagePoller`、`SendService`，公共类型在 `src/contracts.js`。固定 CLI v1.0.100，参数数组与 JSON stdin，不开放通用 shell；真实 API 明确 user。消息/游标原子提交、窗口分页与去重、首次基线不待回复、未知发送不重发、收据保存与精确回查、本人消息来源和完整账号绑定均已实现。

## 实际执行结果

最终全套 **71/71 离线测试通过，0 失败/跳过**，见 `evidence/phase1/offline-run.json`。包含 CLI 契约、中文/emoji流、安全参数、严格时间边界替身、分页新增、去重、原子事务、网络/权限/限流/中止、账户隔离、受控 Node 子进程 SIGKILL 恢复、本人发送/普通回复、未知发送和自身回流。所有数据虚构，没有真实租户访问。

实际锁定 CLI 的版本/校验、help/schema 和 send/reply dry-run 已检查，见 `evidence/phase1/cli-probe.json`。部分 schema 方法确实不可用，已记录为能力限制，未伪称覆盖。C 独立工程审查发现 R01–R10 均已修复；最终 9 项定向回归通过，见 `docs/phase1/validation-review.md`。

验收总表 28 项中，15 项工程/离线检查 passed，13 项真实检查 pending。`--check` 通过；`--gate` 因真实项、实测指标未完成而按预期失败，不能据离线通过完成目标。

没有真实本人登录、会话发现、消息读取或发送，也没有实际凭据隔离/续期、会话规模、轮询延迟、请求总量或真实限流恢复数据。开发入口默认两条选定会话、10 秒间隔只是待验证设置。`listRequestCount` 仅计消息列表 API，不包含身份、发送/回查及不可观测的 CLI 内部请求。

## 继续所需最小准备

1. 本人确定专用应用：在本机私有文件准备 Secret 并提供 App ID/路径，或明确批准官方 CLI 创建专用应用引导；不要聊天传 Secret。
2. 本人批准 `authorization-request.md` 列明的项目外共享 Keychain 与 Application Support 凭据/DPoP 写入、正常续期、本人身份与会话列表发现。当前 CLI 配置目录无法隔离全部共享凭据。
3. 发现后本人选择一条真实私聊与一个测试群，批准有限历史和短时增量范围。
4. 由工具生成精确目标/digest 的四条消息方案，dry-run 后本人批准一次；普通发送结果核对成功后，再回复该消息。未知结果只核对，不自动重发。
5. 保存受控私有真实证据，更新脱敏验收与实测数据；全部门槛通过后提交并显式合并 develop，结束第一阶段。

步骤 1–2 的必要请求已在本会话提出，等待本人回复；这不是取消或暂停目标，也没有将未经回复的选项当成授权。不提前索取尚未形成精确目标的发送许可，不重复索取已经收到的同等许可。

## 复现与交接入口

在主功能 worktree 中：

```sh
node tools/phase1.mjs verify
node --test test/cli/*.test.js test/state/*.test.js test/validation/*.test.mjs
node tools/acceptance.mjs --check
node tools/acceptance.mjs --gate
```

最后一条当前应退出 1。固定资产获取、首次私有配置及真实命令顺序见 `runbook.md`；不要反复 init 覆盖私有配置，也不要 logout 清理。私有凭据、SQLite、真实映射与原文仅放不跟踪 `.local/`；没有全局安装、系统配置修改或 Xcode 协议操作。

第二阶段应读取 `handoff.md`、`product-decisions.md`、`cli-capabilities.md`、`state-contract.md` 和 `design/approved/README.md`。唯一设计源是 `design/approved/ink-blue/vesivo-ink-blue-preview.html`，两份 HTML、五张效果图和原检查记录均已原样归档并校验。第二阶段目前只形成交接契约，尚未实施。
