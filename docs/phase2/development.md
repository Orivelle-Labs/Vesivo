# Vesivo 客户端开发与使用

macOS 15+、Apple Silicon。开发需要 Node24.18.0/npm11、已安装的 Rust1.97.1 与 macOS SDK；最终 `.app` 自带官方 Node24.18.0、飞书CLI1.0.100 和产品worker，用户不需要开发工具或Vite。

## 构建

所有缓存、生成资源与输出留在项目，版本见 `package-lock.json`、`src-tauri/Cargo.lock`、两份 `config/*-lock.json`。首次取得依赖时可使用项目参数选择镜像，不改全局配置。

```sh
npm ci --registry=https://registry.npmmirror.com --cache=.local/npm-cache --no-audit --no-fund
npm run assets:prepare
DEVELOPER_DIR=/Library/Developer/CommandLineTools CARGO_HOME="$PWD/.local/cargo-home" npm run tauri -- build --bundles app --no-sign --ci -- --locked
```

`assets:prepare` 校验官方归档和二进制，复制审核JS及license，生成嵌入原生程序的manifest。每次改变worker后须重新准备并重新构建。生产不包含SendService、测试fixture、私有一期数据或任何凭据。SDK位置仅按当前已安装CLT设置，脚本不接受Xcode协议、不安装全局工具。

本机受限 shell 直接执行 GUI 时曾退出134，未被计为启动成功。实际原生验收通过系统应用启动机制打开项目内独立验收副本：只在该副本的 Info.plist 设置 `LSEnvironment.VESIVO_DATA_DIR` 和系统目录 PATH，产品数据留在项目 `.local/native-acceptance`；WebView 使用非持久存储。正式交付副本没有这些开发路径，两个副本的原生可执行文件及运行资产摘要一致。不会使用全局 launchctl 环境、重定义 HOME 或更改系统设置。

## 最少检查

```sh
npm test
node tools/acceptance.mjs --gate
npm run test:client
npm run build
DEVELOPER_DIR=/Library/Developer/CommandLineTools CARGO_HOME="$PWD/.local/cargo-home" cargo test --locked --manifest-path src-tauri/Cargo.toml
node tools/phase2/acceptance.mjs --check
node tools/phase2/acceptance-bundle.mjs /absolute/path/Vesivo.app
```

最后两项分别检查脱敏证据结构和静态包完整性，均不代替真实原生、飞书和模型服务验收。当前完成状态看 `evidence/phase2/acceptance.json`。

## 使用与数据

双击 `.app` 可打开主窗口。关闭窗口后留在菜单栏，菜单可恢复、暂停只读活动或退出；退出回收本程序进程组。重复启动应激活已有窗口。Mac休眠暂停当前活动，唤醒不自动开始读取或增加许可。

默认数据目录 `~/Library/Application Support/Vesivo`；开发/验收由宿主启动环境 `VESIVO_DATA_DIR` 指向项目私有目录，前端不可指定路径。数据：版本化 `client.sqlite`、原生非敏感 `native.sqlite`、完整账号键隔离的 `accounts/<key>/messages.sqlite`、独立CLI配置引用。首次启动不导入一期工作数据库或证据。

先在图形引导中阅读并接受本机存储说明，再发起连接。官方CLI仍可能使用系统Keychain的lark-cli/keysigner命名空间与 `~/Library/Application Support/lark-cli/` 共享加密目录；隔离配置目录不代表完全隔离凭据。Vesivo自己的模型密钥和连接准备恢复结果使用由本机实例派生的专用Keychain service，不向前端回传已存密钥。

新配置使用锁定官方源码定义的Feishu PersonalAgent注册协议，先将待恢复设备流程和创建结果保存在原生Keychain，再经固定CLI stdin落地。保存失败重试同一attempt，未知结果先恢复；不自动新建、不重置Secret、不logout/revoke。组织权限与本人OAuth、本地会话许可分别展示。完成本人身份核对后，发现会话列表仍不读取任何消息；必须选择受支持会话并签发明确的有限读取许可，手动执行窗口。

只读账本在窗口前预留次数；每次消息分页调用及本应用重试也计入请求额度；每窗身份核验和官方CLI内部凭据/网络交互不计入，不是全部HTTP流量上限。失败、取消和崩溃不返还已预留额度，失败窗口不推进消息游标。恢复、唤醒和再次点击均不重置累计额度。没有第二阶段消息发送能力；未来动作选择与代回复标识只保存设置。

模型只声明OpenAI Chat Completions兼容路径。保存不请求模型，只有本人点击并确认连接测试时发送固定最小请求；没有聊天内容。远程端点可能收费，实际模型请求所需内容会发送到用户选择的服务。模型默认不执行任何代理推理。

删除正文会移除消息/操作中的原文及原始收据，只保留必要内容摘要、ID、游标、UUID和状态用于去重及未知结果核对，删除的正文不会因重叠补读恢复。清除本地配置保留本机消息和执行账本及可复用CLI配置引用。彻底清除会停止活动并移除消息/去重/游标、授权、运行账本及Vesivo专用密钥；仅保留无正文幂等请求收据和单调版本，避免迟到重试误删之后的新配置。官方共享凭据不会被这两个操作退出或撤权。

任务、长期记忆、人工接管识别和自主闭环属于第三阶段；签名、公证与分发验证属于第四阶段。
