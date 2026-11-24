# 第四阶段公共契约与文件所有权

2026-11-24，同一基线提交后各自新建独立分支/worktree。只有主 agent 集成、准备资源、签名和封装；不同时修改同一产物。不读取旧私有数据或继承历史调用额度。所有 fixture 位于各自项目 `.local/phase4-test`，不变更 HOME/CODEX_HOME、共享登录或系统设置。

|角色|独占写入|分支/worktree|
|---|---|---|
|主|根 package/锁、config/、shared/、tools/phase4/、test/phase4/release/、docs/phase4/ 顶层、evidence/phase4/ 顶层|feature/vesivo-phase4-release / .worktrees/vesivo-phase4-release|
|A 原生|src-tauri/（含 Cargo.lock、Tauri、entitlements、icon）、docs/phase4/native/、evidence/phase4/native/|feature/vesivo-phase4-native / .worktrees/vesivo-phase4-native|
|B 升级/连接|src/client/、src/agent/、src/state/、test/phase4/backend/、docs/phase4/backend/、evidence/phase4/backend/|feature/vesivo-phase4-upgrade / .worktrees/vesivo-phase4-upgrade|
|C 体验/说明|client/、test/phase4/ui/、docs/phase4/user/、evidence/phase4/ui/|feature/vesivo-phase4-ux / .worktrees/vesivo-phase4-ux|

跨所有权先向主移交；不修改旧测试断言或历史证据来消除失败。不无故重写已通过的代理业务。原 540 项及三历史 gate 保持，新增检查对应具体改动；独立审查为 A 审主/B、B 审 A/C、主审各自测试与集成。

## 发行资源 manifest（A 与主的固定接口）

schema 1 / phase absent 仍为历史 phase 2；schema 2 / phase 3 仍须原始 binary lock。新增 schema 3 / phase 4，字段如下；所有对象拒绝未知字段、路径/摘要按原严格要求校验：

```json
{
  "schemaVersion": 3,
  "phase": 4,
  "nodeVersion": "v24.18.0",
  "cliVersion": "1.0.100",
  "release": {
    "protocolVersion": 1,
    "bundleIdentifier": "app.vesivo.client",
    "version": "1.0.0",
    "buildNumber": "1",
    "sourceCommit": "40位Git提交",
    "teamIdentifier": "10位AppleTeam",
    "signingIdentitySha1": "40位证书SHA1",
    "upstreamBinaries": {
      "runtime/node": "原始runtime-lock.binary.sha256",
      "cli/lark-cli": "原始cli-lock.binary.sha256"
    }
  },
  "files": [{"path": "runtime/node", "sha256": "签名后SHA256", "executable": true}]
}
```

`release` 仅 schema3 接纳，必须与编译内 manifest 一同受主程序签名保护；最终发行摘要不再同原始二进制摘要比较，但 `upstreamBinaries` 必须等于编译内上游锁。绝不信任可任改的旁 manifest：新协议还须比较磁盘 manifest 与编译内文本。保持明确的完整资源集合（phase3 审阅清单 + 许可证/锁/worker package），拒绝额外空目录、特殊文件和符号链接。最终所有资源进入 `Contents/Resources/resources/`；这里不产生/豁免 `_CodeSignature`。

主提供 `config/release.json` 版本 1.0.0 / build 1（待本人核对可调整）；A 统一 Cargo、Tauri、Info.plist 的版本/build，保留 bundle ID、最低 15.0、规范数据目录与凭据归属。C 可以读取 `config/release.json` 展示版本/手动升级说明，不把配置视为签名/公证成功状态。

主在签嵌套代码前沿用阶段三准备工具验证原始 archive/binary；新增发行工具在签名、生成 manifest 和主编译之间串行运行。A 保留历史默认资产准备可编译；新 schema3 模式由新的工具显式产生，不能让普通 `assets:prepare` 冒称已签发行。

## 离线边界与优先问题

B 先审首次创建/取消恢复、schema 事务、未来版本拒绝、重复启动、unknown/UUID/墓碑/额度保持和彻底清理；用代表性合成 0.3.0 状态做测试，只修确定问题。A 同步检查 native.sqlite 和 Keychain 身份/升级风险，不实际访问 Keychain。C 保持五导航/侧栏/顶栏及定稿 token；补局部首次使用、版本/关于、手动覆盖升级和准确恢复提示，不捏造网址/主体/支持联系人。

任何真实启动、安装、公证、模型/飞书、Keychain 和睡眠操作均由主取得当前具体范围后串行协调。子 agent 只能交付离线实现和合成证据，消息不含真实 ID/token/正文。可用现有项目依赖副本，无 host/global 安装。独立结果报告明确命令、源码提交、通过/失败/忽略、未实测项。
