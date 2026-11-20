# 真实接入的必要授权与具体方案

当前文件是待审阅方案，不构成已获得许可。尚未进行真实飞书账号授权、真实聊天读取或发送。准确 CLI 来源与实现边界见 `cli-capabilities.md`；离线工具可先验证，不需要 Secret。

## 第一次授权：应用、本人账号与项目外写入

请本人选用 **Vesivo 第一阶段专用自建应用**。可以本人在开发者平台准备专用 App ID/Secret 并在本机交互输入；也可以明确授权官方 `config init --new` 引导创建专用应用。不修改现有业务应用权限。不要把 Secret/token 发到聊天中。

项目内写入：此 worktree 的 `.local/lark-config/` 配置与运行数据、`.local/state/` 消息数据库、私有映射/许可/运行摘要。

锁定 v1.0.100 的项目外写入：

- macOS Keychain 中 `service=lark-cli`、`account=master.key` 的加密主密钥（可能关联已有记录）。
- `~/Library/Application Support/lark-cli/` 下加密凭据，含 `appsecret_<appId>.enc`、`<appId>_<userOpenId>.enc`、`tat_v1_<sha256>.enc` 与原子写入临时文件。
- 同一共享目录内的 DPoP 项、`keysigner/key_store.lock`；按实际选择的 provider，可能使用 Secure Enclave 的系统钥匙串记录（tag `keysigner`）、`keysigner/signer.keychain`、`keysigner/keychain.pass`、`keysigner/keys/` 或 `keysigner/software-file/` 中的密钥与锁。具体文件名见能力文档，不预先承诺只用某个 provider，也不变更其安全策略绕过授权。
- CLI 在钥匙串不可访问等条件下存在主密钥文件 fallback，不能把配置目录环境变量当作所有凭据隔离，也不能无条件宣称凭据只在 Keychain。

同应用/同用户可能共享现有凭据。必须先确认实际写入范围再授权；不得重设 HOME/CODEX_HOME 绕过。正常授权或续期会写入新 token/refresh 状态。不会通过 logout 撤销任何既有会话，也不会申请或调用任务/日历写权限。

必要消息权限（锁定源码已核对，实际平台批准仍待验证）：`im:chat:read`、`im:message`、`im:message.p2p_msg:get_as_user`、`im:message.group_msg:get_as_user`、`im:message.send_as_user`。user_info 不另申请手机号/邮箱/员工目录权限。device flow 的 `offline_access` 仅表示请求，不证明实际取得 refresh token。真实授权后只记录续期能力与到期元数据，不记录 token。应用需要由本人/管理员启用并发布相应权限；组织策略不允许时保留真实缺口。

首轮只读许可：确认当前稳定身份、租户与应用；分页列举本人既有私聊及群聊的最小选择信息，不读取未选定会话的消息。发现列表后由本人指定一条测试私聊和一个测试群，再批准有限历史窗口（建议最近 10 分钟，若无适当历史可具体调整）与最多 30 轮、间隔至少 5 秒的短时增量验证。每轮每会话逐页请求，开发入口每会话最多 10 页、单页最多 20 条，读请求最多重试 2 次；请求数按实际结果记录。不要将发现权限当成自动处理授权。

## 第二次授权：有明确目标后的发送

只有在本人选定真实会话后，`send-plan` 才产生可执行计划。每会话普通发送 1 条，并回复该条测试消息 1 条，总计 **4 条**，均以本人身份、原会话、普通回复位置发送，不建立话题回复。

私聊普通发送正文：

> Vesivo 第一阶段接入验证：本人账号普通发送测试（私聊）。无需回复。

私聊回复正文：

> Vesivo 第一阶段接入验证：本人账号原消息回复测试（私聊）。无需回复。

群聊普通发送正文：

> Vesivo 第一阶段接入验证：本人账号普通发送测试（群聊）。无需回复。

群聊回复正文：

> Vesivo 第一阶段接入验证：本人账号原消息回复测试（群聊）。无需回复。

本人批准时应能看到真实目标在私有记录中的对应关系，以及精确计划 digest。先核对普通发送，再将其真实 ID 用作已批准的回复父消息；回查核对 parentId，话题回复位置不在本次验证范围。unknown 停止该操作并核对，不因未收到成功响应而重发。不宣称对方收到或已读。

如需对方或本人手动发送增量探针，应另明确该测试动作；不要求联系其他人、申请无关权限或制造真实限流。高风险故障使用受控替身验证并标为模拟。
