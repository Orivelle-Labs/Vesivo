# Vesivo 1.2.0 构建、升级与回退

1.2.0 使用 v5 资源清单和 Rust 工作进程。本文说明如何在独立工作树中验证新版本。实测范围见[工程验收](rust-1.2.0.md)。1.1.0 过渡版的两轮验证见[历史记录](rust-acceptance.md)，旧实验可在对应提交复现。

## 产品边界

- [构建工具](../../tools/phase4/rust-worker.mjs)在编译宿主前签署 Rust 工作进程。版本化清单绑定最终工作进程摘要、飞书 CLI 及两份许可。应用包没有 Node、旧 JS 业务代码或启动脚本。Vue 在系统 WebView 中运行。
- [宿主](../../src-tauri/src/worker/transition.rs)只接受 v5，逐项核对清单、文件字节、可执行权限和工作进程身份。应用内更新只在正式签名流程嵌入公钥后启用。开发工具和[历史回归夹具](../../tools/phase3/test-fixtures.mjs)继续使用 Node，夹具放在打包目录之外。
- [安装器](../../src-tauri/src/update_install.rs)仍须识别旧应用的 v4 资源及签名，以便核验交换前的版本及回退副本。工程包签名无法通过正式安装检查。
- [启动检查](../../src-tauri/src/lib.rs)在锁内核对[数据库、WAL 与备份](../../src-tauri/src/takeover.rs)。Rust 工作进程先打开本机数据并返回初始快照。确认应用交换、写入成功登记后才能恢复登录和收信。换号需确认，暂停状态及待核对操作继续保留。

## 升级顺序

| 起点 | 下一步 |
| --- | --- |
| 全新安装 | 1.2.0 直接初始化独立数据 |
| 1.0.0 | 旧入口 `latest.json` 保留 1.1.0 原始字节。先安装并打开 1.1.0，完成数据接管 |
| 1.1.0 | 核对[正式回执](../../tools/github/transition-receipt.json)，从目标标签的 `release.json` 获取签名更新 |
| 已完成 1.2.0 接管 | 重启沿用登记。禁止用旧应用直接打开新数据 |

手动跳过 1.1.0、接管中断、备份损坏或登记矛盾时停止并保留现场。未确认交换时可按事务回退，确认后只完成清理。出现新写入时不覆盖原库。详见[用户恢复指南](../phase4/user/guide.md#升级失败与恢复)。

## 可重复检查

在完整历史的干净工作树按[开发环境](../development/build-and-release.md#本地开发)设置项目内缓存、临时目录和隔离数据目录。以下命令无需登录账号。

```sh
node tools/transition/inventory.mjs | cmp - docs/testing/rust-baseline.md
node tools/transition/oracle.mjs | cmp - crates/vesivo-core/src/oracle.json
npm run assets:prepare
npm run test:fixtures
npm run build
npm run test:all
cargo test --locked --offline --workspace
TZ=America/Los_Angeles cargo test --locked --offline -p vesivo-core
node test/github/browser-updates.mjs
```

[行为基线](rust-baseline.md)记录两版旧业务契约。[对照脚本](../../tools/transition/oracle.mjs)对空库逐个调用旧方法，记录准入、错误、修订号和事件。连接、收信、逐条确认与授权规则使用合成回执，原生模型桥接使用模拟服务。

## 本地工程包

在 Apple 芯片 Mac 上将 1.1.0 的四项原始发布文件放到 `.local/previous-release/`，使用已核对的公开更新公钥设置 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY`。为旧安装器测试准备项目内已解包的正式 1.0.0。每轮选一个未用过的目录名，保留已有证据。

```sh
export VESIVO_TEST_ORIGINAL="$PWD/.local/original/Vesivo.app"
export VESIVO_TEST_PAIR=rust-upgrade
node tools/transition/candidate.mjs "$VESIVO_TEST_PAIR"
cargo test --locked --offline -p vesivo --lib updates::install::transition_tests -- --ignored --nocapture
node tools/transition/dmg.mjs "$VESIVO_TEST_PAIR"
for phase in T R stable-T stable-R legacy upgrade
do
  node tools/transition/check-admission.mjs "$VESIVO_TEST_PAIR" "$phase" || exit 1
done
cargo build --offline --locked -p vesivo --example owned_runtime_plan
node tools/transition/check-restore.mjs "$VESIVO_TEST_PAIR"
```

- [候选构建](../../tools/transition/candidate.mjs)核对公开归档签名与四项摘要，原样解包到 T。R 使用同一份已签名飞书 CLI，宿主和工作进程为临时签名。工程包系统版本为 1.2.0，界面按未打标签的源码显示开发版及短提交号。
- T/published.json 和 R/engineering.json 保存对应清单。R/media/verified.json 记录 DMG 验证、只读回挂与文件比对。工程归档不能用于正式更新。交换测试先核对正式安装器拒绝工程包，再独立驱动真实文件事务和随包进程。
- [接管测试](../../tools/transition/check-admission.mjs)在私有副本中从固定提交编译 1.1.0 验证逻辑，依次加载开发基线与 [1.0.0 合成数据](../../tools/transition/stable-fixture.mjs)，对两版应用各启动两次。legacy 使用原版验签函数检查正式包与临时签名反例。upgrade 从已发布的 1.1.0 源码编译安装器，验证它能识别 v5 结构并拒绝临时签名。
- [登录恢复测试](../../tools/transition/check-restore.mjs)在禁网环境对两版原始 worker 使用[限定命令的模拟 CLI](../../tools/transition/fixture-cli.rs)。检查身份、重复启动、缺失 DPoP、换号和访问隔离。测试替身不进入应用。

## 正式验证

正式流程还需验证三条签名升级路径、原版和当前版验包器、真实窗口启动与退出、双清单和发布作业的独立核验，见[验证指南](validation.md#正式版的离线升级演练)。工程包、本地回放和模拟回执均不能放行发布。真实账号、外部服务、系统注销和重启另行验收。
