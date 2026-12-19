# 开发、构建与发布

前端为 Vue/TypeScript/Vite，原生壳为 Tauri/Rust，连接与代理 worker 使用随包 Node 和官方飞书 CLI。命令以 [package.json](../../package.json)、[Cargo 清单](../../src-tauri/Cargo.toml)、[发布配置](../../config/release.json)及源码为准。

## 环境与开发

使用已准备的 Node 24.18.0、npm 11.16.0、锁定 Rust、macOS SDK 和项目依赖。依赖按锁文件准备，优先使用项目配置的镜像；缺少前置条件时先补齐，不修改宿主工具、系统默认环境或签名信任。

```sh
npm ci
npm run dev
npm run typecheck
npm run build
```

Vite 监听 `127.0.0.1:1428`，端口占用即失败。网页开发不证明原生钥匙串、飞书、Codex 或真实托盘工作。准备资源使用 `npm run assets:prepare`，下载及二进制来源受 config 下锁文件约束，不用宿主 PATH 替换生产资源。

## 检查选择

文档检查链接、锚点、图片、固定输入和工具引用；运行逻辑变化才扩展相应测试。现有入口：

```sh
npm test
npm run test:client
npm run test:agent
npm run test:release
```

命令覆盖集合和合成/实机边界见[验证指南](../testing/validation.md)。Rust 检查使用项目缓存与临时目录：

```sh
mkdir -p .local/tmp
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export CARGO_HOME="$PWD/.local/cargo-home"
export CARGO_TARGET_DIR="$PWD/.local/target"
export TMPDIR="$PWD/.local/tmp"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-module-cache"
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib
```

环境路径以已准备的实际工具为准。命令本身不安装工具，不接受 Xcode 许可或切换系统默认配置。

## 当前自签名分发

当前选择由 [release.json](../../config/release.json)及[release-scope.json](../../config/release-scope.json)定义：Apple Silicon、自签名 DMG、手动升级；当前候选与已验收范围见[候选说明](../phase4/release-candidate.md)。不将早期 Developer ID/公证计划当成当前发布前提，也不把自签名当成 Apple 默认信任。

[版本脚本](../../tools/version.mjs)读取当前提交上的 `v主版本.次版本.修订号` 稳定标签。仅一个匹配时采用该版本，出现多个匹配时停止打包。无匹配标签时客户端显示「开发版 · 短提交号」，macOS 包版本使用 `0.0.N`。构建号 `N` 取当前提交可达的 Git 提交数，构建时需保留完整历史和标签。发布流程只在独立构建目录写入版本，仓库清单保留占位值。

`npm run release:plan` 查看[自签名工具](../../tools/phase4/self-signed-release.mjs)的串行计划，`npm run release:preflight` 核对现有前置条件。实际构建、签名、封装及安装使用当次明确范围和已准备的安全签名引用；这里不附带操作授权。

构建要求已提交且干净源码；验证原始 Node/CLI 来源后签嵌套代码，生成与编译内容绑定的资源 manifest，再签主应用。最终 DMG 只读挂载核对完整容器、摘要、指南及许可证。包可构建、签名有效、实机业务、升级和分发分别提供证据，不用重新签名覆盖原封存候选。

[使用指南](../phase4/user/guide.md)为随包资源，打包器和完整性校验直接读取其当前路径。调整其内容会改变新产物的指南摘要；不修改旧回执冒充旧包已重新验收。

## 其他构建入口

[engineering-bundle.mjs](../../tools/phase4/engineering-bundle.mjs)仅核对未签名工程包资源，不证明发行。保留的 [release.mjs](../../tools/phase4/release.mjs)是独立 Developer ID/Apple 公证流程；只有另行选择该分发方案并准备对应前置条件时使用。任何上传、安装、推送、标签或公开 Release 按当前明确范围执行。

设计和独立 HTML 预览见[设计规范](design.md)。本地构建产物、临时日志和真实私有输入位于项目自有忽略目录，不累积成新的阶段文档。
