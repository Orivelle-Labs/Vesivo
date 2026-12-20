# 青雀的开发、构建与发布

命令均在 Vesivo 仓库根目录执行。桌面端使用 Vue、TypeScript、Vite 和 Tauri，工作进程与业务核心使用 Rust，飞书接入保留随包 CLI。依赖和脚本见 [package.json](../../package.json)及 [Cargo 清单](../../Cargo.toml)。

## 本地开发

准备 Node 24.18.0、npm 11.16.0、项目指定的 Rust 工具链和 macOS SDK。首次准备前端依赖时按锁文件执行 `npm ci`。已有匹配的依赖时，直接选择所需入口。

| 目的 | 命令及结果 |
| --- | --- |
| 查看网页界面 | `npm run dev` 启动 Vite，固定监听 `127.0.0.1:1428`，端口占用即停止。 |
| 检查类型或构建前端 | `npm run typecheck` 只做类型检查。`npm run build` 先检查类型，再生成前端产物。 |
| 准备原生资源 | `npm run assets:prepare` 按 [Node 锁文件](../../config/runtime-lock.json)和 [CLI 锁文件](../../config/cli-lock.json)准备资源。 |
| 在原生壳中开发 | 资源就绪后运行 `npm run tauri -- dev`。[Tauri 配置](../../src-tauri/tauri.conf.json)会启动前端开发服务，避免另开一个占用同端口的 Vite。 |

网页预览只覆盖前端。原生凭据、飞书连接、菜单栏和退出行为需要各自的运行环境。测试选择见[验证指南](../testing/validation.md)。

使用项目内已有的 Rust 缓存执行离线库测试时，可在当前终端采用以下环境。`DEVELOPER_DIR` 应指向本机已准备的开发工具。

```sh
mkdir -p .local/tmp
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export CARGO_HOME="$PWD/.local/cargo-home"
export CARGO_TARGET_DIR="$PWD/.local/target"
export TMPDIR="$PWD/.local/tmp"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-module-cache"
cargo test --offline --locked --workspace
```

[构建入口](../../tools/phase4/rust-worker.mjs)先编译并签署私有程序，再把最终摘要编入宿主。开发和内部工程包使用临时签名。正式包要求固定证书和标识。资源校验失败立即停止，不能从 PATH 选择执行器。见[过渡版演练](../testing/rust-transition.md)。

## 版本来源

[版本脚本](../../tools/version.mjs)按当前提交计算版本。构建号 `N` 为从该提交可达的 Git 提交数，构建环境需保留完整历史和标签。只检查直接指向当前提交、形如 `v1.2.3` 的稳定标签。

| 匹配数 | 显示与打包行为 |
| --- | --- |
| 0 | 界面显示「开发版 · 短提交号」，包版本为 `0.0.N`。 |
| 1 | 界面显示该标签，包版本取去掉 `v` 的版本号。 |
| 多个 | 版本有歧义，停止构建。 |

仓库清单保留 `0.0.0` 和构建号 `0` 等占位值。[Tauri 入口](../../tools/tauri.mjs)传递计算结果，发行流程只在独立构建目录写入版本。历史产物的版本和摘要仅对相应字节有效。

首次正式版为 1.0.0，验收从全新安装开始。[首发检查清单](../testing/validation.md#100-首发验收)按提交区分源码检查、实机回执、分发包和应用内更新验证。

## 自签名 DMG

[分发配置](../../config/release.json)指定 Apple 芯片 Mac、专用自签名证书，默认手动升级，只有正式标签构建会嵌入更新公钥。应用仍叫 Vesivo。自签名版本未经过 Apple 公证。签名方案的历史依据见[分发决策](../phase4/adr-002-self-signed-distribution.md)。

1. 用 `npm run release:plan` 查看[自签名工具](../../tools/phase4/self-signed-release.mjs)的执行计划，用 `npm run release:preflight` 核对已准备的前置条件。构建使用已提交且干净的源码、锁定的资源和当次指定的签名身份。
2. 核对封存的 v4 文件和 CLI 来源，签署嵌套代码及 Rust 工作进程，生成与编译内容绑定的资源清单，再签主应用。随包许可和第三方通知按[许可证清单](../../config/third-party-license-lock.json)核对。
3. [打包脚本](../../tools/phase4/dmg.mjs)在项目内挂载临时 HFS+ 映像，用 [Swift 脚本](../../tools/phase4/dmg.swift)绘制山水、帆船和拖拽提示并写入 Finder 布局，再卸载、压缩和签名。打包不需要控制 Finder。
4. 只读挂载最终 DMG，核对证书、容器、应用、资源、指南和许可证。背景图和 Finder 布局也计入文件摘要，并检查背景引用是否指向当前卷。测试、实机安装、升级和实际分发的结果分别记录。

在 macOS 上运行 `node --test test/phase4/release/dmg.test.mjs`，用合成应用检查两种签名方式共用的布局、实际挂载和文件替换。调整视觉时另用 Finder 打开测试包，检查左边的 Vesivo、右边的 Applications、箭头和「拖到右侧即可安装」。卷根目录只放应用、指向 `/Applications` 的链接，以及隐藏的背景和 Finder 布局。

[离线指南](../phase4/user/guide.md)随应用保存在 `Vesivo.app/Contents/Resources/Vesivo-Guide.md`。签名证书信息保存在分发清单中。修改指南会改变后续产物的文件摘要。[完整性工具](../../tools/phase4/integrity.mjs)核对构建所用的指南，复核旧包时使用对应版本的输入和原始收据。

[工程包工具](../../tools/phase4/engineering-bundle.mjs)检查未签名工程包资源。[Developer ID 与公证工具](../../tools/phase4/release.mjs)属于另一条发行路径。历史自签名实测范围见 [Vesivo 1.0.0 build27](../phase4/release-candidate.md)。

## GitHub Actions 与应用内更新

三条工作流只构建 macOS arm64。GitHub 托管构建使用官方源，按仓库锁文件和固定工具链安装。工作流产物可能被下载，上传范围限于指定文件。

| 入口 | 触发条件和输出 |
| --- | --- |
| [Vesivo CI](../../.github/workflows/build.yml) | 推送或 PR 到 develop 做回归，目标为 main 时构建并解压核对工程 ZIP 和清单。也可手动运行。无签名权限。 |
| [自签名测试包](../../.github/workflows/macos-self-signed.yml) | 仅在 main 手动运行。生成自签名 DMG，保留手动升级。 |
| [正式版](../../.github/workflows/release.yml) | 在 main 手动选择已有稳定标签可演练签名与验包。推送稳定标签才会创建或续传草稿并发布。 |

GitHub 的 `codesign` 环境只允许分支 `main` 和标签 `v*.*.*`，仅 macOS 签名作业使用。以下四项按环境 Secret 保存。公钥放在仓库 Actions 变量中。

| 名称 | 内容 |
| --- | --- |
| `CODESIGN_CERTIFICATE_P12_BASE64` | Vesivo 自签名证书及私钥的 P12 文件做单行 Base64 编码，证书须匹配仓库公开指纹。 |
| `CODESIGN_CERTIFICATE_PASSWORD` | P12 导出密码。 |
| `TAURI_SIGNING_PRIVATE_KEY` | 独立的 Tauri 更新签名私钥文件原文。 |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 更新私钥的独立密码。 |
| `VESIVO_RELEASE_UPDATER_PUBLIC_KEY` | 对应的 `.key.pub` 文件原文，仅去掉结尾换行。 |

两套私钥均须保留独立安全备份。现有客户端只接受内嵌的更新公钥和应用证书，直接更换会中断旧版本的更新路径。发布作业使用工作流自带的 GitHub 令牌，只有该作业申请仓库内容写权限。

正式标签须是 main 历史中某个提交唯一的稳定标签，且版本高于已有正式版。封包后核对 DMG 内的应用与更新归档，使用 Tauri 签名绑定目标版本，再用客户端原生校验器验证实际更新包。发布时复核标签指向、文件大小和 SHA-256，保留同名冲突草稿供人工核对，不覆盖正式版。

1.1.0 的发布协议要求提供 `Vesivo-vX.Y.Z-macos-arm64.dmg`、同名前缀的 `.app.tar.gz` 及 `.app.tar.gz.sig`，还有 [latest.json](https://github.com/Orivelle-Labs/Vesivo/releases/latest/download/latest.json)。旧版始终从这个地址取得 1.1.0。后续 v5 预演复制原始清单，并以单独的 `release.json` 指向 v5。接管登记成功的客户端从固定仓库分页选版。本分支禁止正式打包或发布 v5。后续检查频率、安装确认与备份见[随包指南](../phase4/user/guide.md#应用内更新)。签名验包通过后仍需区分实际安装、跨版本重启和数据迁移的实测结果。
