# 青雀验证指南

按改动选择最少必要检查。源码测试、受控服务、原生实机、真实账号和分发包各自回答不同问题。报告应写明版本、环境、实际操作、通过项和仍未验证的范围。

Rust 版先查阅[行为基线与测试映射](rust-baseline.md)、[接管演练](rust-transition.md)和[本地实测记录](rust-1.2.0.md)。依次执行 `npm run assets:prepare`、`npm run test:fixtures` 后使用 `cargo test --workspace --locked --offline` 检查 Rust 服务、工作进程和原生壳。历史 JavaScript 套件继续用于对照。

首次启动原生开发版前，按[本地开发](../development/build-and-release.md#本地开发)指定项目内独立数据目录。不要让开发版接管日常账号的数据。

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

### 正式版的离线升级演练

[正式工作流](../../.github/workflows/release.yml)使用[原版安装器](../../tools/transition/verify-original.sh)验证三条升级路径，分别从 1.0.0 升至 1.1.0、从 1.1.0 升至待发版、从上一正式版升至待发版。每次从对应的固定提交编译安装器。上一正式版使用该提交的完整源码，保留编译时引用的前端资源。各版独立构建，核对签名归档，演练交换、中断、回滚与重试。

待发版的原生更新器还会独立验证上一正式版到待发版的升级。随后在 GitHub 的 macOS 运行机上[隔离启动](../../tools/transition/signed-startup.mjs)各版应用，并用另一个空目录全新启动待发版。检查窗口、工作进程、数据库、重启、接管登记和退出。使用空账号，不登录飞书，不注销或重启操作系统。通过后才上传正式发布资产。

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

[首发工具](../../tools/phase4/first-release.mjs)只核对 1.0.0 的全新安装及当时的更新能力。旧版证据按候选提交、版本、构建号和实际签名产物绑定。`--check` 检查已有清单和待完成项，`--gate` 还要求正式标签、更新公钥、原签名目录及完整发行文件。不要用首发报告判定后续版本是否可发布。

## 四期版本核对

[四期校验器](../../tools/phase4/acceptance.mjs)在 `--check` 时也会比较报告头与[当前发布配置](../../tools/phase4/integrity.mjs)。现存报告绑定 `1.0.0`、构建号 `27`。当前配置由[版本脚本](../../tools/version.mjs)根据 Git 标签和可达提交数生成。开发提交的版本通常为 `0.0.N`。

遇到 `Invalid phase-four evidence header` 时，先比较这两组版本与构建号，再核对阶段、架构、最低系统和报告结构。若版本不同，检查不能通过。保留旧报告的原始版本和结果，新版本需要自己的产物与验收记录。

四期 `--gate` 还要访问对应的封存产物并核验真实签名。仅有源码和公开记录无法代替原始 DMG，重新构建的文件也不能用来核对旧摘要。
