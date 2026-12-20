# 开发与发布

从 Vesivo 仓库根目录执行命令。桌面端由 Vue、Tauri 和 Rust 工作进程组成。组件职责见[运行架构](../architecture/runtime.md)，跨版本验收见[过渡版演练](../testing/rust-transition.md)。

## 本地开发

使用 [.node-version](../../.node-version)、[package.json](../../package.json) 和 [Rust 工具链](../../rust-toolchain.toml)指定的版本，准备 macOS SDK。首次构建使用 `npm ci`，已有依赖时按需选择下列入口。

| 目标 | 命令 |
| --- | --- |
| 预览界面 | `npm run dev`，访问 `http://127.0.0.1:1428`。网页预览不提供原生凭据或菜单栏 |
| 检查前端 | `npm run typecheck` 只做类型检查，`npm run build` 还会生成前端产物 |
| 准备原生资源 | `npm run assets:prepare` 核对 [v4 封存清单](../../config/transition-v4.json)，按锁文件准备兼容资源和飞书 CLI |
| 启动原生客户端 | 先指定下方的独立数据目录，再执行 `npm run tauri -- dev`。命令会启动前端服务 |
| 验证变更 | 按[验证指南](../testing/validation.md)选择 Rust、界面、兼容性或安装测试 |

**隔离开发数据。** [宿主](../../src-tauri/src/data_directory.rs)在 `~/Library/Application Support` 下分别使用 `Vesivo`、`Vesivo-Development` 和 `Vesivo-Engineering` 存放正式版、`0.0.N` 开发版和带版本号的工程样包数据。[接管逻辑](../../src-tauri/src/takeover.rs)拒绝开发版接管旧库，开发登记也不能用于正式升级。演练时用下列命令创建项目内临时目录，避免接触日常账号。真实登录和系统钥匙串另行验证。

```sh
mkdir -p .local/tmp
export VESIVO_DATA_DIR="$(mktemp -d "$PWD/.local/tmp/vesivo-data.XXXXXXXX")"
export TMPDIR="$PWD/.local/tmp"
export CARGO_HOME="$PWD/.local/cargo-home"
export CARGO_TARGET_DIR="$PWD/.local/target"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-module-cache"
```

[工作区](../../Cargo.toml)使用根目录的 `Cargo.lock`。首次在这个缓存中构建时，先用 `cargo fetch --locked --target aarch64-apple-darwin` 准备依赖。已有缓存时可直接用 `cargo test --locked --offline --workspace`。如需指定开发工具，将 `DEVELOPER_DIR` 指向可用的 Xcode 或 Command Line Tools。

## 界面与图标

[首页预览](../../README.md)取自 1.1.0 工程候选的概览页，使用模拟账号、消息、任务和学习记录。更新时同步检查[浅色](../assets/showcase/overview-light.png)与[深色](../assets/showcase/overview-dark.png)，避免展示真实会话。[设计稿](../../design/approved/ink-blue/vesivo-ink-blue-standalone.html)用于核对初始布局和配色，现行文案以[客户端](../../client/pages/)为准。

[标志母版](../../client/assets/vesivo-mark.svg)由墨蓝色对话气泡和留白的确认勾组成，主色 `#0B4A80`。修改母版后运行 `npm run brand:generate` 更新[应用和菜单栏图标](../../src-tauri/icons/)。需要独立素材包时，用 `npm run brand:generate -- --export .local/Vesivo-Logo` 导出到尚未创建的目录。

## 版本与构建

[版本脚本](../../tools/version.mjs)依赖完整历史与标签。构建号是当前提交可达的提交数 N。仅识别直接指向当前提交的稳定标签 `vX.Y.Z`。没有标签时生成 `0.0.N` 并在界面显示短提交号，同一提交有多个稳定标签时停止。仓库清单保留占位值，发行流程在暂存目录写入版本。

[工作进程构建工具](../../tools/phase4/rust-worker.mjs)先生成并签署 `Contents/Helpers/vesivo-worker`，再把签名后的摘要编入宿主。1.1.0 封存 Node 和旧 JS 资源供旧版验包，实际业务由 Rust 执行。开发工具仍使用 Node。资源校验失败时停止，不从系统路径查找替代程序。

## 自签名 DMG

[分发配置](../../config/release.json)指定 macOS arm64、应用标识和专用证书。自签名包未经过 Apple 公证。[工程包](../../tools/phase4/engineering-bundle.mjs)、自签名包与 [Developer ID 分发流程](../../tools/phase4/release.mjs)的验证结果分别记录。

1. 在干净的已提交源码上执行 `npm run release:plan` 和 `npm run release:preflight`，核对锁定资源、依赖与签名条件。
2. [签名工具](../../tools/phase4/self-signed-release.mjs)核验封存资源、飞书 CLI 和嵌套程序，生成资源清单并签署主应用。第三方通知按[许可清单](../../config/third-party-license-lock.json)核对。
3. [打包工具](../../tools/phase4/dmg.mjs)生成 Finder 布局与背景。卷根目录只展示 Vesivo 和指向 `/Applications` 的链接。通过 `node --test test/phase4/release/dmg.test.mjs` 核对合成应用的布局、转换与只读回挂。
4. 实际 DMG 需只读回挂，检查证书、文件摘要、应用、背景和布局。更新归档中的应用应与 DMG 内逐文件一致。

[离线指南](../phase4/user/guide.md)随包写入 `Contents/Resources/Vesivo-Guide.md`。修改指南会改变产物摘要。复核历史包时，[完整性检查](../../tools/phase4/integrity.mjs)需要对应版本的输入和原始回执。

## GitHub Actions 与应用内更新

| 工作流 | 触发和输出 |
| --- | --- |
| [CI](../../.github/workflows/build.yml) | 推送或 PR 到 develop 运行回归，目标为 main 时还会构建并核验工程 ZIP。支持手动运行，无签名权限 |
| [自签名测试包](../../.github/workflows/macos-self-signed.yml) | 仅在 main 手动运行，生成手动升级的 DMG |
| [正式版](../../.github/workflows/release.yml) | 在 main 手动选择已有稳定标签可演练签名与验包。推送稳定标签会进入发布流程 |

签名作业在 `codesign` 环境使用四项 Secret。`CODESIGN_CERTIFICATE_P12_BASE64`、`CODESIGN_CERTIFICATE_PASSWORD` 用于应用签名，`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 用于更新归档。对应更新公钥保存在仓库变量 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY`。旧客户端依赖固定证书与更新公钥。私钥分别保管，只有发布作业需要仓库内容写权限。

[发布脚本](../../tools/github/release.mjs)检查稳定标签、main 历史、递增版本、归档签名和资产摘要。仅正式构建嵌入更新公钥。同名冲突草稿保留供核查，不覆盖正式发布。

1.1.0 的四项资产为 DMG、`.app.tar.gz`、`.app.tar.gz.sig` 和 [latest.json](https://github.com/Orivelle-Labs/Vesivo/releases/latest/download/latest.json)。过渡版上线后，旧客户端通过该清单获取 1.1.0。内部 v5 演练保留原清单，用 `release.json` 指向新归档。当前流程禁止正式发布 v5。

有关用户侧操作，见[应用内更新](../phase4/user/guide.md#应用内更新)。首次发行的独立证据见[1.0.0 首发验收](../testing/validation.md#100-首发验收)。
