# 青雀验证指南

按改动选择最少必要检查。源码测试、受控服务、原生实机、真实账号和分发包各自回答不同问题。报告应写明版本、环境、实际操作、通过项和仍未验证的范围。

过渡版先查阅[行为基线与测试映射](rust-baseline.md)、[接管演练](rust-transition.md)和[本地实测记录](rust-acceptance.md)。执行 `cargo test --workspace --locked --offline` 检查 Rust 服务、工作进程和原生壳。历史 JavaScript 套件继续用于对照。

## 按改动选择检查

| 改动范围 | 检查入口和重点 |
| --- | --- |
| README 或专题文档 | 核对本地链接、标题锚点、图片、脚本引用和 `git diff --check`。从[首页](../../README.md)检查用户、维护和历史资料能否到达。 |
| 随包指南 | `node --test test/phase4/ui/settings-guide.test.mjs` 检查安装、签名、授权和恢复说明。指南应能单独阅读，实际打包时按[随包路径](../development/build-and-release.md#自签名-dmg)核对内容。 |
| 阶段依据与诊断输入 | 保留验证器直接引用的路径、二期的三处条件标记和[固定诊断计划](../operations/diagnostics.md#旧版诊断工具)的原始字节。按下文运行相应的报告校验。 |
| CLI、消息和存储 | `npm test` 覆盖 CLI 契约、消息状态和一期验证器。检查去重、身份和未知操作恢复。 |
| 客户端、连接和 IPC | `npm run build` 包含类型检查，再运行 `npm run test:client`。按改动核对账号切换、取消、迟到请求和持久化。 |
| 代理、任务和记忆 | `npm run test:agent` 重点检查会话范围、发送确认、用量、接管、学习授权和中断恢复。 |
| 原生、凭据、升级和分发 | `npm run test:release` 以及受影响的 [Rust 测试](../development/build-and-release.md#本地开发)。系统钥匙串、实际签名、安装和物理睡眠另行实测。 |
| GitHub Actions 与应用内更新 | `npm run test:all` 包含发布脚本、工作进程和界面回归。`npm run build` 后运行 `node test/github/browser-updates.mjs`，用隔离 Chrome 和模拟 IPC 检查下载、取消、延后和忙碌拒绝。Rust 库测试覆盖签名、缓存、解包、数据库快照和目录交换。仅正式封包后单独运行 `updates::install::tests::release_archive`。 |
| 真实业务 | 确定本次获准的账号、会话、资料、模型、费用和停止条件。记录实际返回、工具回读与任务完成依据。保留失败、跳过和未知状态。 |

脚本覆盖范围以 [package.json](../../package.json) 为准。针对真实账号或远端写入的复核应先查原收据。历史许可已结束，不能凭旧计划重发或补做付费请求。

### 两个正式版本的离线升级演练

在隔离的构建副本中，将前一个版本的完整发布文件放入 `.local/previous-release/`，待验版本放入 `.local/github-release/`。验证 v5 时从对应版本目录读取 `release.json`，保留指向 1.1.0 的 `latest.json`。使用相同的更新公钥和应用证书，设置 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY` 及目标版本的 `VESIVO_RELEASE_TAG` 后运行下列命令。测试只在项目内解包和交换应用目录，用合成 SQLite 数据验证启动中断、旧应用回退及重试成功。它不会安装或运行应用。

```sh
VESIVO_TEST_UPGRADE_PAIR=1 cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib updates::install::tests::release_archive -- --ignored --exact --nocapture
```

## 阶段记录与原始回执

下表数字来自各阶段已保存的报告。它们描述各自的版本和调整后的范围。原始 JSON 在 `evidence/` 下，历史阶段页保留校验工具所用的路径。

| 阶段与报告 | 当时的结果 | 按主题追溯 |
| --- | --- | --- |
| [一期 · 飞书 CLI](../../evidence/phase1/acceptance.json) | 28 项通过，含实测与离线模拟 | [接口交接](../phase1/handoff.md) · [消息与回读](../phase1/validation-review.md) · [到期修正](../phase1/post-completion-review.md) |
| [二期 · 桌面端](../../evidence/phase2/acceptance.json) | 17 项通过，3 项未运行 | [三项条件](../phase2/acceptance.md) · [原生应用复核](../phase2/review.md) · [中断修正](../phase2/post-completion-review.md) |
| [三期 · 代理与业务](../../evidence/phase3/acceptance.json) | 调整后的 24 项通过，物理睡眠另列未测 | [三类实际业务](../phase3/real-acceptance-plan.md) · [包与源码](../phase3/review.md) · [完成审计](../phase3/completion-audit.md) · [离线复核](../phase3/post-completion-review.md) |
| 三期旧版模型 | 早期工程观测与最终调用分开记录 | [接入决策](../phase3/adr-002-local-codex.md) · [环境复核](../phase3/local-codex-review.md) · [结束状态](../phase3/local-codex-handoff.md) |
| [四期 · 分发](../../evidence/phase4/acceptance.json) | 14 项通过、2 项替换、1 项移除、1 项未运行 | [自签名决策](../phase4/adr-002-self-signed-distribution.md) · [1.0.0 build27 产物与限制](../phase4/release-candidate.md) |

以下命令在仓库根目录执行。前三项校验已保存的阶段报告及其依据，不会重新执行当年的真实操作。

```sh
node tools/acceptance.mjs --gate
node tools/phase2/acceptance.mjs --gate
node tools/phase3/acceptance.mjs --gate
node tools/phase4/acceptance.mjs --check
```

## 1.0.0 首发验收

首发按 Apple 芯片 Mac 全新安装验收，预发布版迁移不在范围内。应用内更新从已具备更新能力的正式版开始验证，覆盖取消、失败恢复和重启。保留历史报告，当前候选使用[独立检查工具](../../tools/phase4/first-release.mjs)。

1. 在完整历史的候选提交执行 `node tools/phase4/first-release.mjs --init`。清单写入 `.local/first-release/1.0.0/<提交号>/acceptance.json`，重复执行不会覆盖。切换提交需重新生成。
2. 运行 `node tools/phase4/first-release.mjs --check` 检查清单及已有回执。查看 `pending` 了解未完成项。真实飞书验证要包含群免打扰、明确 @ 本人和排除会话三种情况。
3. 在同一签名环境保留 `.local/phase4-self-signed/<run>/` 下的应用、DMG 与 `artifact.json`，以及 `.local/github-release/` 中的四个发布文件。把清单的 `run` 设为签名目录名，重新检查，取得 `binding` 中的六个摘要。
4. 在清单旁为通过的每项保存同名 JSON 回执，再将该行 `status` 改为 `passed`。回执复制清单的 `schemaVersion`、`scopeId`、`candidate` 和对应行的 `checks`，以 `caseId` 记录行 ID。写明 `status: "passed"`、`actual: true`、`simulated: false` 和实测结果 `observed`。除源码工程检查外，还需完整 `binding`。独立复核须记录 `nonAuthor: true` 和 `blockingOpen: 0`。
5. 在唯一正式标签 `v1.0.0` 对应的干净提交，使用构建时的 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY` 运行 `node tools/phase4/first-release.mjs --gate`。只有 `complete: true` 表示本地验收完成。该命令不会签名、推送或发布，也不能阻止其他工作流发布。

## 四期版本核对

[四期校验器](../../tools/phase4/acceptance.mjs)在 `--check` 时也会比较报告头与[当前发布配置](../../tools/phase4/integrity.mjs)。现存报告绑定 `1.0.0`、构建号 `27`。当前配置由[版本脚本](../../tools/version.mjs)根据 Git 标签和可达提交数生成。开发提交的版本通常为 `0.0.N`。

遇到 `Invalid phase-four evidence header` 时，先比较这两组版本与构建号，再核对阶段、架构、最低系统和报告结构。若版本不同，检查不能通过。保留旧报告的原始版本和结果，新版本需要自己的产物与验收记录。

四期 `--gate` 还要访问对应的封存产物并核验真实签名。仅有源码和公开记录无法代替原始 DMG，重新构建的文件也不能用来核对旧摘要。
