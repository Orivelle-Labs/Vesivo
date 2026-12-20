# Vesivo 1.1.0 本地过渡演练

1.1.0 使用 Rust 处理所有桌面业务，继续调用固定版本的飞书 CLI。过渡包保留旧安装器识别的 v4 资源。内部 1.2.0 样包使用 v5 验证下一跳，两者都禁止回退到旧工作进程。这里的工程包只用于隔离测试。

构建 106 修复了[首轮复核](rust-acceptance.md#首轮独立复核)发现的控制冲突、接管和账号恢复问题。复测结果、工程包及未验证项见[第二轮独立复核](rust-acceptance.md#第二轮独立复核)。

## 入口与故障边界

- [业务基线](rust-baseline.md)区分 v1.0.0 和开发分支。封存文件由[摘要清单](../../config/transition-v4.json)锁定。Vue 和构建工具仍使用 npm。
- [原生启动](../../src-tauri/src/lib.rs)先区分正式、开发与工程数据目录，再识别交换事务。[接管检查](../../src-tauri/src/takeover.rs)在锁内检查目录、数据库版本和 WAL。原库开始写入前，要完成备份、私有副本试开和完整性检查。
- [更新清理](../../src-tauri/src/update_cleanup.rs)在撤销待处理标记前登记清理进度。中断后核对版本、事务和目录，再删除对应副本。若回退至 1.0.0，先核对还原已完成并移除快照，旧应用可能留下不含消息的登记目录。
- [私有程序](../../crates/vesivo-worker/src/main.rs)接管旧版的进程锁，原生壳核实持有者、模型元数据与初始快照。持久化本地检查、确认应用、写入成功登记后才开放收信。中断期间不新增登录、不轮换凭据、不重派未知操作。
- 旧数据须由 1.1.0 完成接管。全新数据可直接在内部 v5 初始化。登记缺失或矛盾、备份损坏、已有新写入时保留现场。看到“请先安装并打开”时应退出当前版本，先完成受支持版本的接管。
- [选版](../../src-tauri/src/updates.rs)只读取固定仓库的正式记录。原入口保留 1.1.0 的原始清单。v5 使用独立清单和签名。实际安装由[原生安装器](../../src-tauri/src/update_install.rs)复核，生产验证始终要求固定签名，工程包必须被拒绝。

## 可重复检查

在完整历史的独立工作树中准备[开发环境](../development/build-and-release.md#本地开发)，使用项目缓存和测试目录。以下命令不会要求登录飞书或模型。

```sh
node tools/transition/inventory.mjs | cmp - docs/testing/rust-baseline.md
node tools/transition/oracle.mjs | cmp - crates/vesivo-core/src/oracle.json
npm run assets:prepare
npm run build
npm run test:all
cargo test --locked --offline --workspace
TZ=America/Los_Angeles cargo test --locked --offline -p vesivo-core
```

[对照脚本](../../tools/transition/oracle.mjs)在独立空库逐个调用旧版方法，记录准入、错误种类、修订号与状态事件。另有固定的偏好、重复提交、休眠、暂停与更新序列。首份快照仅替换引擎字段，并固定随机的关注会话标识。连接、收信、任务与外部动作的成功场景由核心测试使用合成回执，原生凭据和模型桥另用独立的模拟服务。

## 工程样包

需要 Apple 芯片 Mac、已提交的干净源码和项目内一份已签名的原版应用。将下列 ORIGINAL 指向项目内已解包的 v1.0.0。脚本复核嵌套程序的证书、标识、权限与上游锁，使用其封存 Node 和 CLI 字节。工程宿主与 Rust 子程序仅用 ad hoc 签名。所有路径都在本次工作树的 .local 子目录下。每轮选择新的目录名保留旧记录。

```sh
export VESIVO_TEST_ORIGINAL="$PWD/.local/original/Vesivo.app"
export VESIVO_TEST_PAIR=transition
node tools/transition/candidate.mjs "$VESIVO_TEST_PAIR" "$VESIVO_TEST_ORIGINAL"
cargo test --locked --offline -p vesivo --lib updates::install::transition_tests -- --ignored --nocapture
node tools/transition/dmg.mjs "$VESIVO_TEST_PAIR"
for phase in T R stable-T stable-R legacy
do
  node tools/transition/check-admission.mjs "$VESIVO_TEST_PAIR" "$phase" || exit 1
done
cargo build --offline --locked -p vesivo --example owned_runtime_plan
node tools/transition/check-restore.mjs "$VESIVO_TEST_PAIR"
```

两份 engineering.json 分别保存提交、版本、构建号、工作进程和归档摘要。T/media/verified.json 记录 DMG 只读回挂、布局和逐文件比对。工程演练会实际解包、交换目录、回退、重试并在原生监督下启动两个工作进程。网络关闭的驻留观察使用 kqueue 记录所测子进程从监听建立至退出的派生事件，覆盖快照、拒绝请求、休眠与唤醒信号。未覆盖登录过的 CLI 子树、完整 GUI 或物理睡眠。

[接管工具](../../tools/transition/check-admission.mjs)只向候选源码的测试副本加入断言。T 和 R 依次打开开发基线的合成数据。stable-T 和 stable-R 按相同顺序打开由 [v1.0.0 原始源码生成的旧库](../../tools/transition/stable-fixture.mjs)。每条路径使用单独的数据目录。legacy 从固定的 v1.0.0 Git 对象提取解包和验签函数，对照已签名原版和临时签名的 T。

[静默恢复测试](../../tools/transition/check-restore.mjs)另行使用两个包内原始 worker 和[限定命令的模拟 CLI](../../tools/transition/fixture-cli.rs)，禁用网络。它直接验证 worker 与子进程之间的调用，不通过宿主验签入口。只允许读取登录状态和本人身份。模拟 CLI 还会检查宿主、原生库、更新目录、其他凭据及旧缓存隔离。夹具不进入应用，历史 JS 只在开发阶段生成对照数据。

## 正式验证仍需独立取证

公开发布前必须另用正式签名的两份归档和受支持安装目录，运行[原版验包器和签名升级检查](validation.md#两个正式版本的离线升级演练)，逐版验证安装、真实 GUI 启动、注销和重启。原版验 T 与 T 验原版是两个方向。工程目录交换只覆盖文件事务和本地数据。公开重定向、更新频道、真实授权、收信、发送、日历、模型费用及长期驻留均需各自的证据。
