# 当前固定 Codex 代码身份的单次只读核对

2026-11-30。原已批准启动诊断实际运行一次，文件比较返回 `sdk_file_binding_changed`，在管理检查和 SDK 启动前停止。当前摘要和版本没有保存在该冻结工具的失败收据中，不能推断为自动更新、篡改或某个新版本。原新增文件检查 1 次已消耗；启动／日志均未执行，不能以其余额再次读取代码或后验改写预期。

下一步只申请新增 **1 次固定代码文件的只读身份核对**，逻辑 Codex 准备阶段 10→11。唯一目标是 `/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`。使用已准备的项目内 Node 工具，一次有界字节流计算 SHA-256、长度及文件稳定性元数据；同一字节流可提取有界版本字符串提示。提示可能来自依赖，不等同于运行版本或兼容通过；没有可靠提示也不追加运行 `--version`、读取其他文件或猜版本。

SDK 执行、登录、OAuth、管理偏好 API、钥匙串、飞书、模型、工具回合及外部业务写入全部为 0。不会启动 Vesivo、调用 codesign／plutil、读取应用 plist、宿主 Codex 配置／认证／全局指令、安装或修改任何外部程序。本轮不复用上一轮父 HOME 单次例外；核对工具的 HOME／CFFIXED_USER_HOME／CODEX_HOME／XDG／TMPDIR 均置于项目内新目录，清空其他继承环境，不更改系统环境变量或本机配置。

工具只允许固定批准文件 `.local/codex-code-identity/owner-approval.json`，要求当前用户、0600、普通文件、无符号链接／硬链接、最多 64 KiB。批准使用 14 个闭合字段：`schemaVersion:1`、`ownerApproved:true`、`plan:{path,sha256}`、`tool:{path,sha256}`、上述 `executable`、`maximumFileChecks:1`、`maxBytes:536870912`、`maxDurationMs:30000`，以及 `sdkExecution`／`login`／`oauth`／`models`／`configurationReads`／`configurationWrites` 全为 `false`。plan／tool 路径分别固定为本方案和 `tools/phase4/codex-code-identity.mjs`，两份引用也仅允许 path／sha256。实际批准前不创建该记录，不访问目标文件。

实际核对先创建唯一 `.local/codex-code-identity/check-01` 和不可覆盖的检查保留记录。代码以 no-follow／nonblocking 只读打开，拒绝父路径符号链接、非普通文件、过大或组／其他人可写的目标；打开描述符的前后 dev／ino／size／mode／mtime／ctime 必须稳定，总读长度等于记录大小。最多 512 MiB；结果须在 30 秒时限内完成才接受，Root 外层启动器同样设置 30 秒终止期限。文件变化、超限、超时、读失败或没有完整收据则本次检查结束，不重复、不接受为稳定身份。原始代码片段、完整错误或任意路径不落盘；只保存固定类别、摘要、长度、有限版本提示及检查状态，项目内目录 0700、收据 0600。

Root 串行执行；A 实现工具并仅以合成文件检查，B 做非作者源审，Root 汇总准确工具 SHA 与检查记录供本人审阅。准备期不读取安装代码或访问真实账号。本方案批准后也只形成代码身份材料；取得新身份后另核对官方固定源码、隔离和协议兼容性，不自动扩展支持版本、修改产品 pin 或重发原诊断。模型仍 16/18，已报 6,310、未知冻结 135,166、阈值余 22,364；飞书 22/28、身份 39/40 不变。
