# 青雀的开发、构建与发布

命令均在 Vesivo 仓库根目录执行。桌面端使用 Vue、TypeScript、Vite 和 Tauri，工作进程使用随包 Node 与飞书 CLI。依赖和脚本见 [package.json](../../package.json)及 [Cargo 清单](../../src-tauri/Cargo.toml)。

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
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib
```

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

[分发配置](../../config/release.json)指定 Apple 芯片 Mac、专用自签名证书和手动升级。应用仍叫 Vesivo。自签名版本未经过 Apple 公证。签名方案的历史依据见[分发决策](../phase4/adr-002-self-signed-distribution.md)。

1. 用 `npm run release:plan` 查看[自签名工具](../../tools/phase4/self-signed-release.mjs)的执行计划，用 `npm run release:preflight` 核对已准备的前置条件。构建使用已提交且干净的源码、锁定的资源和当次指定的签名身份。
2. 核对原始 Node 和 CLI 来源，签署嵌套代码，生成与编译内容绑定的资源清单，再签主应用。随包许可和第三方通知按[许可证清单](../../config/third-party-license-lock.json)核对。
3. 封装后只读挂载最终 DMG，核对证书、容器、应用、资源、指南和许可证，记录源码提交、版本、构建号和摘要。测试、实机安装、升级和实际分发的结果分别记录。

[离线指南](../phase4/user/guide.md)同一份内容会进入 `Vesivo.app/Contents/Resources/Vesivo-Guide.md` 和 DMG 根目录的 `使用与恢复.md`。修改指南会改变后续产物的文件摘要。[完整性工具](../../tools/phase4/integrity.mjs)核对构建所用的指南，复核旧包时使用对应版本的输入和原始收据。

[工程包工具](../../tools/phase4/engineering-bundle.mjs)检查未签名工程包资源。[Developer ID 与公证工具](../../tools/phase4/release.mjs)属于另一条发行路径。历史自签名实测范围见 [Vesivo 1.0.0 build27](../phase4/release-candidate.md)。
