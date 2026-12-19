# 自签名切片公共契约与所有权

2026-11-25。先提交本契约、scope/config及公钥后，三子agent从同一提交新建各自功能分支/worktree；旧分支/产物/缓存保留。所有真实签名、Keychain、App启动、账户/模型动作由主串行协调。

同日后续覆盖：按本人新指令，材料改放 `~/Download/Vesivo-Signing-20261125`，当前源码仅留公开pin、不保留DER。原生以编译内config四字段精确绑定signer；工具在真正使用材料和检查签名产物时核对实际证书、用途、私钥匹配及指纹。初始公钥DER截点及旧源审收据保留历史来源。最新所有权与最少完成条件见 [材料位置契约](signing-materials-location.md)。

|角色|独占文件|独立分支/worktree|
|---|---|---|
|主|根config/package/shared、tools/phase4（下列C移交除外）、test/phase4/release（C移交除外）、docs/evidence顶层；私钥/签名/DMG及真实调用总账|feature/vesivo-self-signed-release / .worktrees/vesivo-self-signed-release|
|A 原生|src-tauri/、docs/phase4/native/、evidence/phase4/native/|feature/vesivo-self-signed-native / .worktrees/vesivo-self-signed-native|
|B 6/7/8后端验收|src/client/agent/state（只修确定问题）、test/phase4/backend/、docs/phase4/backend/、evidence/phase4/backend/；隔离升级fixture和可审阅的真实验收方案|feature/vesivo-self-signed-upgrade / .worktrees/vesivo-self-signed-upgrade|
|C 范围/UX|client/、docs/phase4/user/、evidence/phase4/ui/、test/phase4/ui/；明确移交tools/phase4/acceptance.mjs、test/phase4/release/acceptance.test.mjs和evidence/phase4/acceptance.json|feature/vesivo-self-signed-ux / .worktrees/vesivo-self-signed-ux|

4槽位持续采用主+3子agent，跨文件先移交；A/B交叉源审，主审工具/测试，非作者核最终签名产物。不要并行签/改同一产物。不要读取真实私有库/登录或传递真实ID/密钥/原消息。

## manifest4协议（主与A）

```json
{
  "schemaVersion": 4,
  "phase": 4,
  "nodeVersion": "v24.18.0",
  "cliVersion": "1.0.100",
  "release": {
    "protocolVersion": 2,
    "bundleIdentifier": "app.vesivo.client",
    "version": "1.0.0",
    "buildNumber": "2",
    "sourceCommit": "40位Git提交",
    "signer": {
      "kind": "self-signed",
      "subject": "Vesivo Code Signing",
      "certificateSha256": "config/release.json.signing中固定的64位摘要",
      "certificateSha1": "同一DER的40位摘要"
    },
    "upstreamBinaries": {"runtime/node": "原始官方摘要", "cli/lark-cli": "原始官方摘要"}
  },
  "files": [{"path": "runtime/node", "sha256": "最终签名后摘要", "executable": true}]
}
```

所有对象精确字段、拒绝未知字段；schema/protocol/kind交叉严格。signer逐值绑定编译内config.signing公钥pin，不接受空Team/任意旁manifest。保持完整27资源/18源/目录/执行位/有界无symlink读取。`upstreamBinaries`仅原始来源锁，`files`仅最终发行字节。schema3/Developer ID旧规则和回归保留；schema4不能降级去绕过证书身份。A将Tauri bundleVersion改2，版本1.0.0、bundleID和规范数据/Keychain服务不变。

## 范围矩阵（C）

config/release-scope.json是本人本次明确调整的记录。Apple签名要求由code_signing自签名要求替代；Apple公证由distribution_artifact自签名DMG要求替代，旧行标replaced/removed而非passed。macos15行removed_by_owner，不再阻挡gate；最低15.0声明未改、不能显示15实测通过。Gate仍要求资源真实签名运行、真实签名/DMG、6/7/8及其余未豁免实际项目；artifact必须真实self_signed_sealed_acceptance_pending、固定证书、最终字节一致，不接纳ad-hoc或模拟收据。

旧phase1/2/3 gate和原保护不改；原phase4 Developer ID证据规则用版本化分支或明确scope fixture保留，不把旧断言随手删掉。当前scope不能靠把全部cases写passed绕过真实证据。最终产物、签名及Gatekeeper状态分开如实记载。

## 6/7/8准备（B）

优先审清最终App GUI路径所需的最小连接/模型调用条件；确认生产AgentRuntime的只读memory_search等是否能在真实本人已核对/受控会话、空历史范围下走真实模型→工具→结果回模型，不以fake host或SDK固定测试冒充整个产品闭环。只准备方案与隔离fixture，真正账号/模型/Keychain由主执行。

准备0.3.0基线到build2的合成代表数据与前后snapshot检查，包括非活动API密钥/合成Codex配置、任务/记忆墓碑、消息UUID/游标/accepted/verified/unknown、许可和已用冻结；不seed生产目录。真实凭据读写须在批准的专用测试服务，API localhost替身验证凭据只算local_service，真实服务第6项另计。不要新增任意IPC/路径/执行测试旁路到产品。

缓存仅复制既有项目构建缓存，TMPDIR/CLANG/CARGO均项目内，离线locked。完成必要定向检查即提交，不重复上一轮已通过而字节未改的全套。
