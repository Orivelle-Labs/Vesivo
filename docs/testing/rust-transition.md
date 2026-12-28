# macOS 的 Rust 升级演练

这里验证旧数据接管、应用交换和恢复。日常升级见[用户指南](../phase4/user/guide.md#应用内更新)，正式签名包见[发布验收](validation.md#正式版的离线升级演练)。历史构建的实测结果见 [1.1.0 与 1.2.0 工程验收](rust-acceptance.md)。

## 接管与回退

| 起点 | 验证重点 |
| --- | --- |
| 全新安装 | 直接初始化新数据，重启后继续使用同一份登记。 |
| 1.0.0 | 旧入口 `latest.json` 固定为 [1.1.0 过渡版](../../tools/github/transition-receipt.json)。必须先安装并打开过渡版，完成数据接管。 |
| 1.1.0 | 从目标标签的 `release.json` 核对 v5 更新。新版[宿主](../../src-tauri/src/worker/transition.rs)使用精简资源，[安装器](../../src-tauri/src/update_install.rs)仍需识别可回退的旧版 v4 资源和签名。 |
| 已完成 v5 接管 | 检查重复启动和更新后的登记。禁止旧应用直接打开已接管的新数据。 |

[启动检查](../../src-tauri/src/lib.rs)持锁核对数据库、WAL 与备份。工作进程打开本机数据并返回初始快照，确认应用交换和写入登记后才能恢复登录、收信。核对换号确认、暂停状态和未决操作是否保留。

- [解包](../../src-tauri/src/update_install.rs)先在目标卷检查展开内容所需空间，另留 8 MiB。[接管预检](../../src-tauri/src/takeover/files.rs)按数据库和附属文件体积的四倍另加 8 MiB 计算。已保存的归档和应用也会占用空间。
- 确认前可按事务回退，确认后只继续登记或清理。遇到跳版、备份损坏、登记矛盾或新增写入时保留现场，按[升级失败与恢复](../phase4/user/guide.md#升级失败与恢复)处理。

## 行为核对

在完整历史的独立工作树中按[本地开发](../development/build-and-release.md#本地开发)准备工具链和隔离目录。用项目指定的 Node 版本校验[业务对应表](rust-baseline.md)和[旧客户端的空库行为](../../tools/transition/oracle.mjs)。两条命令均应无差异。

```sh
node tools/transition/inventory.mjs | cmp - docs/testing/rust-baseline.md
node tools/transition/oracle.mjs | cmp - crates/vesivo-core/src/oracle.json
```

普通业务回归见[验证指南](validation.md#按改动选择检查)。涉及时区和夏令时，另运行 `TZ=America/Los_Angeles cargo test --locked --offline -p vesivo-core`，复跑结果单列。

## 本地工程包

这组工具固定使用 1.1.0 正式包（T）和以当前源码构建、版本写作 1.2.0 的工程样包（R）。R 使用临时签名，不能作为正式更新。仅在 Apple 芯片 Mac 上使用未打标签的干净提交，准备好本地依赖、[原生资源与历史夹具](../development/build-and-release.md#本地开发)后再执行。

1. 将 1.1.0 的四项原始发布文件放到 `.local/previous-release/`，设置已核对的更新公钥 `VESIVO_RELEASE_UPDATER_PUBLIC_KEY`。该目录在本次演练中专供 1.1.0 使用。
2. 将解包的 1.0.0 正式应用放到 `.local/original/Vesivo.app`。为 `VESIVO_TEST_PAIR` 选择尚未使用的目录名，保留已有回执。
3. 在仓库根目录依次执行以下命令。任一步失败时先核对对应回执。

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

| 检查 | 应核对的结果 |
| --- | --- |
| [构建](../../tools/transition/candidate.mjs)与 [DMG](../../tools/transition/dmg.mjs) | `.local/$VESIVO_TEST_PAIR/` 下的 `T/published.json`、`R/engineering.json` 记录资源与摘要。两包共用已签名的飞书 CLI。`R/media/verified.json` 记录 DMG 只读回挂及逐文件比对。 |
| [文件交换](../../src-tauri/src/transition_tests.rs) | 正式验包器拒绝工程包。独立事务使用实际归档、目录交换和随包工作进程，验证中断、回退、重试与重启。 |
| [接管与验包](../../tools/transition/check-admission.mjs) | 开发基线和 [1.0.0 合成数据](../../tools/transition/stable-fixture.mjs)均先交给 T，再交给 R，各启动两次。另用原版验签函数及 1.1.0 安装器验证正式包和临时签名反例。 |
| [登录恢复](../../tools/transition/check-restore.mjs) | 两个工作进程在禁网环境配合[模拟 CLI](../../tools/transition/fixture-cli.rs)检查同一身份、重启、缺少设备绑定、换号和访问隔离。 |
