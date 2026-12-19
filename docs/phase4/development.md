# 第四阶段构建、发行与证据

当前交付为 **1.0.0 / build27 自签名候选**，按本人2026-12-01调整范围完成验收；Developer ID／Apple公证及macOS15实测已由本人替代或移出本轮要求，sleep/wake仍未测。当前产物、范围与最终复核见 [release-candidate.md](release-candidate.md)、[final-distribution-audit.md](final-distribution-audit.md) 和 `config/release-scope.json`。

以下保留最初Developer ID工程工作流及当时的“未完成／gate必须失败”截点，不作为当前自签名候选状态。当前自签名脚本入口为 `npm run release:plan`／`npm run release:preflight`；验收需在持有原封存候选及其忽略收据的发行工作树中执行 `node tools/phase4/acceptance.mjs --gate`。普通源码checkout缺少私有产物时会报告缺失，不能据此改写历史验收或创建伪收据。

默认首发身份 1.0.0 / build 1，arm64，macOS15+，bundle ID `app.vesivo.client`，人工 DMG 安装/覆盖升级。规范数据目录与专用 Keychain service 派生规则保持。版本不表示已经签名、公证或可分发。

## 本轮条件

本人已将 Developer ID Application 证书暂缓并设为缺口；只使用本机，当前系统实际为 macOS27.2.1/Apple Silicon；已有飞书桌面登录。上述决定不构成 macOS15 实测、干净用户首次配置、真实飞书/模型额度、签名或公证的替代许可。历史真实额度全部关闭，63418未知冻结仅保留历史来源，不触碰原私有账本。

本机既有 CLT 可用 `notarytool 1.1.4 (43)` 和 stapler。默认 Xcode 有未接受许可，使用进程级 `DEVELOPER_DIR=/Library/Developer/CommandLineTools`，不接受许可、不切系统默认、不修改 Keychain 或安全保护。已有 Node24.18.0/npm11.16.0、Cargo与纯项目构建缓存复用，没有全局依赖安装。

## 最少工程验证

```sh
node --test test/cli/*.test.js test/state/*.test.js test/validation/*.test.mjs test/phase2/*.test.mjs test/phase3/agent/*.test.mjs test/phase3/integration/*.test.mjs test/phase3/ui/*.test.mjs test/phase4/release/*.test.mjs test/phase4/backend/*.test.mjs test/phase4/ui/*.test.mjs
node tools/acceptance.mjs --gate
node tools/phase2/acceptance.mjs --gate
node tools/phase3/acceptance.mjs --gate
node tools/phase4/acceptance.mjs --check
node tools/phase4/release.mjs preflight
```

原540回归保留。新用例只针对来源/篡改、签名/Apple收据绑定、迁移失败/中断、首次attempt恢复及GUI主入口。`--check` 只检查第四阶段证据结构；`--gate` 要求所有真实首发门槛及最终产物，当前必须失败，不能把证书暂缓写成通过。

Rust测试/构建的环境使用项目内缓存与临时目录，先创建 `.local/tmp`：

```sh
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export CARGO_HOME="$PWD/.local/cargo-home"
export CARGO_TARGET_DIR="$PWD/.local/target"
export TMPDIR="$PWD/.local/tmp"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-module-cache"
node tools/phase3/prepare-assets.mjs
cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --lib
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$PWD=." npm run tauri -- build --config config/release-build.json --bundles app --no-sign --ci -- --locked --offline
```

默认资产准备保留历史 schema2/phase3 和原始官方二进制锁；不生成伪签名的 schema3 manifest。发行构建用独立overlay清除devUrl/beforeDevCommand，保留常规开发配置；用单个encoded rustc参数映射项目构建路径（兼容含空格目录），不继承未审阅编译旗标。首个未映射工程包保留为发现来源，不能作为发行包。构建只验证源码/工具兼容。其应用只能放在 `.local/phase4-engineering/` 并标记 unsigned engineering，不形成正式候选、DMG或压缩包。补随包指南/第三方通知后可运行 `node tools/phase4/engineering-bundle.mjs <工程app路径>`；这个检查明确不证明运行、签名、公证或普通用户安装。

## 正式签名和公证的串行工具

`node tools/phase4/release.mjs plan` 返回确切顺序及影响。所有写入归于 `.local/phase4/<run>/`，新run不能覆盖旧证据。只有本人提供安全引用并批准对应实际操作后才运行其余步骤：

```text
build --run <run> --identity-sha1 <已批准Developer ID证书SHA1> --team <TeamID> [--keychain <既有路径>]
submit-app --run <run> --notary-profile <既有profile>
poll-app --run <run>
package --run <run>
submit-dmg --run <run> --notary-profile <既有profile>
poll-dmg --run <run>
seal --run <run>
```

以上子命令均通过 `node tools/phase4/release.mjs` 调用。build先要求干净已提交源码及锁定官方下载archive，再验证原始binary，逐项签 Node/CLI，生成schema3/phase4最终资源摘要并编译，Tauri `--no-sign` 避免重签嵌套代码，最后签 `.app`。只读取签名包内公开证书核对SHA1；不从Keychain导出证书或私钥。Node仅allow-jit，host/CLI空权限；最终V8实际运行仍需真实签名验收。

submit先持久化上传意图，再记录Apple submission ID；响应丢失保持unknown，不能重传来猜测。poll只查该ID，要求Accepted、正确archive SHA和无警告/问题日志，随后staple/validate。不是上传成功即公证成功。package只接纳已经装订的app，DMG含品牌名、应用、Applications链接及中文引导。seal校验签名/票据、只读挂载最终DMG并比较内含app完整清单，然后卸载并封存最终摘要。

日志、Apple原始收据、公开证书元数据及构建产物留在忽略的项目私有目录；公开证据仅记录必要摘要和静态类别，不带账号、正文、密钥、工作数据库或私有原件。脚本不会导入/导出签名私钥、创建profile、改变默认Keychain、接受Xcode协议、安装应用、清登录、关闭Gatekeeper、移除隔离或改外部Codex。

`artifact.json` 的 `apple_sealed_acceptance_pending` 只表示Apple封存和静态容器检查完成，仍不表示普通用户首发完成。最终证据必须另有干净用户/真实分发、首次GUI开通、两模型、0.3.0安装升级和凭据、15/较新系统、原生生命周期及正常sleep/wake，并由非作者复核最终字节。必要项不齐不合main、不公开上传/push/tag/Release。
