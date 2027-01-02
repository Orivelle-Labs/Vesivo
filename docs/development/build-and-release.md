# 开发与发布

以下命令从 Vesivo 仓库根目录运行，原生开发和发行面向 macOS arm64。另见[组件职责](../architecture/runtime.md)、[跨版本演练](../testing/rust-transition.md)和[Windows 工程包](windows.md)。

## 本地开发

使用 [.node-version](../../.node-version)、[package.json](../../package.json) 和 [Rust 工具链](../../rust-toolchain.toml)指定的版本，准备 macOS SDK。首次构建使用 `npm ci`，已有依赖时按需选择下列入口。

| 目标 | 命令 |
| --- | --- |
| 预览界面 | `npm run dev`，访问 `http://127.0.0.1:1428`。网页预览不提供原生凭据或菜单栏 |
| 检查前端 | `npm run typecheck` 只做类型检查，`npm run build` 还会生成前端产物 |
| 准备原生资源 | `npm run assets:prepare` 按[锁文件](../../config/cli-lock.json)准备飞书 CLI、许可和 v5 资源清单 |
| 准备历史回归 | `npm run test:fixtures` 核对 [v4 封存清单](../../config/transition-v4.json)，将 Node 和旧 JS 单独放在 `.local/test-v4/`。运行完整 Rust 测试前执行一次 |
| 启动原生客户端 | 选未打正式标签的提交，按下方配置独立数据目录并准备依赖、原生资源，再执行 [`npm run tauri -- dev`](../../tools/tauri.mjs)。它会启动前端服务，不要另占 1428 端口 |
| 验证变更 | 按[验证指南](../testing/validation.md)选择 Rust、界面、兼容性或安装测试 |

**隔离开发数据。** [宿主](../../src-tauri/src/data_directory.rs)在 `~/Library/Application Support` 下分别使用 `Vesivo`、`Vesivo-Development` 和 `Vesivo-Engineering` 存放正式版、`0.0.N` 开发版和带版本号的工程样包数据。[接管逻辑](../../src-tauri/src/takeover.rs)拒绝开发版接管旧库，开发登记也不能用于正式升级。演练时用下列命令创建项目内临时目录，避免接触日常账号。真实登录和系统钥匙串另行验证。

```sh
mkdir -p .local/tmp .local/cargo-home .local/clang-module-cache
export VESIVO_DATA_DIR="$(mktemp -d "$PWD/.local/tmp/vesivo-data.XXXXXXXX")"
export TMPDIR="$PWD/.local/tmp"
export CARGO_HOME="$PWD/.local/cargo-home"
export CARGO_TARGET_DIR="$PWD/.local/target"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-module-cache"
```

[工作区](../../Cargo.toml)使用根目录的 `Cargo.lock`。首次在这个缓存中构建时，先用 `cargo fetch --locked --target aarch64-apple-darwin` 准备依赖。原生资源与历史夹具就绪后，按[验证指南](../testing/validation.md#按改动选择检查)运行离线回归。如需指定开发工具，将 `DEVELOPER_DIR` 指向可用的 Xcode 或 Command Line Tools。

## 界面与图标

[首页预览](../../README.md)取自 1.1.0 工程候选的概览页，使用模拟账号、消息、任务和学习记录。更新时同步检查[浅色](../assets/showcase/overview-light.png)与[深色](../assets/showcase/overview-dark.png)，避免展示真实会话。[设计稿](../../design/approved/ink-blue/vesivo-ink-blue-standalone.html)用于核对初始布局和配色，当前布局与文案见[概览页](../../client/pages/OverviewPage.vue)。

[标志母版](../../client/assets/vesivo-mark.svg)由墨蓝色对话气泡和留白的确认勾组成，主色 `#0B4A80`。修改母版后运行 `npm run brand:generate` 更新[应用和菜单栏图标](../../src-tauri/icons/)。需要独立素材包时，用 `npm run brand:generate -- --export .local/Vesivo-Logo` 导出到尚未创建的目录。

## 版本与构建

[版本脚本](../../tools/version.mjs)依赖完整历史与标签。构建号是当前提交可达的提交数 N。仅识别直接指向当前提交的稳定标签 `vX.Y.Z`。没有标签时生成 `0.0.N` 并在界面显示短提交号，同一提交有多个稳定标签时停止。仓库清单保留占位值，发行流程在暂存目录写入版本。

[工作进程构建工具](../../tools/phase4/rust-worker.mjs)先生成并签署 `Contents/Helpers/vesivo-worker`，再把签名后的摘要编入宿主。自 1.2.0 起 macOS 采用 v5 资源清单。暂存构建将工作进程摘要、CLI 与许可摘要、上游锁、版本、构建号、提交和证书标识写入清单。原生开发入口以未版本化的模板编译，要求原始 CLI 和编译时绑定的工作进程。Node 仅供开发、构建和历史测试使用。资源校验失败时停止，不从系统路径查找替代程序。

## 自签名 DMG

[分发配置](../../config/release.json)指定 macOS arm64、应用标识和专用证书。自签名包未经过 Apple 公证。[工程包](../../tools/phase4/engineering-bundle.mjs)和自签名包分开验收。旧 [Developer ID 流程](../../tools/phase4/release.mjs)已停用。

1. 在已提交的干净工作树准备依赖和原生资源。用 `npm run release:plan` 查看签名计划，`npm run release:preflight` 检查配置和构建条件。预检通过不代表已签名。
2. [签名工具](../../tools/phase4/self-signed-release.mjs)在暂存副本签署并复核飞书 CLI 和 Rust 工作进程，生成 v5 清单，再编译并签署主应用。第三方通知按[许可清单](../../config/third-party-license-lock.json)核对。
3. [打包工具](../../tools/phase4/dmg.mjs)生成 Finder 布局与背景。卷根目录只展示 Vesivo 和指向 `/Applications` 的链接。通过 `node --test test/phase4/release/dmg.test.mjs` 核对合成应用的布局、转换与只读回挂。
4. 实际 DMG 需只读回挂，检查证书、文件摘要、应用、背景和布局。更新归档中的应用应与 DMG 内逐文件一致。

[离线指南](../phase4/user/guide.md)原样写入 `Contents/Resources/Vesivo-Guide.md`，修改后须重新核对产物摘要。指南在应用内独立存在，链接限本页锚点或完整网址。历史包按对应版本的输入和回执做[完整性检查](../../tools/phase4/integrity.mjs)。

## GitHub Actions 与应用内更新

| 工作流 | 触发和输出 |
| --- | --- |
| [macOS CI](../../.github/workflows/build.yml) | 推送或 PR 到 `develop` 运行[常规回归](../../.github/actions/prepare-native/action.yml)。目标为 `main` 时跳过回归，构建并验证工程 ZIP。支持手动运行，无发行签名权限 |
| [自签名测试包](../../.github/workflows/macos-self-signed.yml) | 仅在 `main` 手动运行，生成需要手动升级的 DMG |
| [macOS 正式版](../../.github/workflows/release.yml) | 推送稳定标签 `vX.Y.Z` 后执行来源检查、回归、签名和发布。在 `main` 手动指定标签只演练 |
| [Windows 工程验收](../../.github/workflows/windows.yml) | 推送到 `develop` 或 PR 到 `develop`、`main` 均运行[四项验收](../testing/windows.md#自动验收)，上传回执。另见专用分支和手动入口 |
| [Windows 测试包](../../.github/workflows/windows-test-installer.yml) | 在 `develop` 手动指定接收方公钥，验证安装包后交付[加密附件](windows.md#通过-actions-获取测试包)。普通 `develop` 推送不会生成测试包 |

macOS 自签名测试包与正式包都在 `codesign` 环境使用 `CODESIGN_CERTIFICATE_P12_BASE64` 和 `CODESIGN_CERTIFICATE_PASSWORD` 签署应用。正式流程另用 `TAURI_SIGNING_PRIVATE_KEY` 和 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 签署更新归档，把仓库变量 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY` 编入正式应用。旧客户端依赖固定证书与更新公钥。两份私钥分开保管，只有发布作业需要仓库内容写权限。

### 更新资产与发布核对

v5 正式版保留五项文件。DMG 用于安装，`.app.tar.gz` 和 `.app.tar.gz.sig` 用于更新，另有两份清单。

- [latest.json](https://github.com/Orivelle-Labs/Vesivo/releases/latest/download/latest.json) 必须与 [1.1.0 正式回执](../../tools/github/transition-receipt.json)中的清单逐字节一致，让 1.0.0 用户先完成数据接管。
- 从 1.1.0 起，[选版逻辑](../../src-tauri/src/update_manifest.rs)优先取当前次版本的最新补丁。已是最新补丁时，再取同一主版本中下一个次版本的最新补丁。v5 目标从该标签的 `release.json` 获取归档和签名。另见[双平台兼容顺序](windows.md#共用更新清单)。
- 同一主版本仍有更高版本但缺少相邻次版本，或缺少整个下一主版本时，提示缺少中间版本并停止。核对历史失败和连接失败分别提示。仅剩下一主版本可选时，macOS 客户端提示该主版本下最高的正式版本，用户确认后才打开 Vesivo 官方仓库中对应标签的说明。此路径不读取新主版本的清单、归档或缓存，不启动安装和迁移。

[发布脚本](../../tools/github/release.mjs)核对稳定标签及 `main` 历史，要求正式版本递增。读取 GitHub Latest 的标签、提交和五项文件摘要。演练已发布标签时选择其前一正式版。首次 v5 升级另核对 [1.2.0 正式回执](../../tools/github/first-v5-receipt.json)。

签名和发布作业分别复核 1.1.0 及上一正式版的文件和更新签名。[升级演练](../testing/validation.md#正式版的离线升级演练)覆盖原版安装器、中断恢复、回滚和重启。打包作业绑定历史回执、目标提交和新文件摘要，发布作业在创建草稿和公开前复核摘要及 Latest。发现缺失、冲突或验签失败即停止，保留冲突草稿，不覆盖正式发布。
