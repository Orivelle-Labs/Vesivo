# Codex 启动错误分类独立审查

C 对 A 的固定源码提交 `d20eb765ce2da83e6e1d34503fb221556ea10282`（基线 `a1a6292665d171564a4da203a93a697479f18a5f`）及作者文档截点 `7a5214b0b87d76c0413264d6eed47dcd93be3508` 做了非作者只读审查，未发现本范围内的实质阻塞。产品差异仅为 `src-tauri/src/codex.rs` 的启动结果解析、固定文案分类及同文件三个纯函数测试；C 未修改产品源码，也未重跑测试。

官方来源使用 A 已准备的公开缓存，锁定 OpenAI Codex `581161ab41e643d942e1e1b5f561034060bf18e3`。C 实际阅读并重算以下四文件的 SHA-256 / Git blob，与缓存 tree.json 及作者收据逐值一致：startup_config.rs 45–76、177–189 的成功/错误封装和 configLoad 后备；config_errors.rs 22–49 的配置前缀及 cloudConfigBundle；JSONRPCErrorError.json 3–18 的 int64 code、string message、任意 data；config/src/loader/mod.rs 635–666 的读取失败包装。未重新联网获取源码，也未将作者额外的零值 override 研究当作本次独立结论。

分类条件与这些来源一致。code 要求官方 int64 类型，message 要求固定配置前缀，data.reason 只接受 configLoad / cloudConfigBundle；仅 configLoad 的 detail 以官方精确文件读取包装开头时进一步分为 config_file_read。其它结构或标记落到 other，不从自由文本猜测权限、文件位置、认证或网络原因。四个分支均只构造既有 NativeError(kind=unsupported) 的固定中文文案；没有新增 IPC 字段、原错误持久化、路径/URL/账号/token/切片/摘要输出。新增 canary 测试审查涵盖任意嵌套数据和序列化回复，测试原值均为合成内容。

任意顶层 error（含 null、标量、数组、空对象及未知形状）在版本或 requirements 验证前仍立即失败，分类不允许继续会话。拆出的版本/requirements 验证尾段与基线逐字相同；inspect、verify、run 的 startup_check 调用及其后才进入会话的顺序未改。参数、profile、机器策略、沙箱、身份/配置核对、low、预算、取消和其它拒绝路径没有被此差异改写。固定类别提供下一次获准失败时的有限诊断，不能证明实际根因。

保存日志 `first.log` 是 A 的 3 项新增测试首过（129 filtered），`profile-regression.log` 是 A 的 1 项既有合成 profile 测试首过（131 filtered）；两份日志均 0 failed / 0 ignored，摘要与作者收据匹配。共 3 新唯一 + 1 既有、两次执行，不把测试内部形状矩阵或编译计作额外用例，也不称为 C 的重新执行。精确命令及摘要见 [独立收据](../../../evidence/phase4/ui/codex-startup-classification-independent.json)。

Root 实际 build9 首失败只保留了通用 GUI 提示，原 stdout/error 没有保存，原因仍未知；本审没有补读真实 profile 或还原原错误。C 的 GUI / App / SDK / CLI / 启动 probe / 网络 / Keychain / 实时数据库 / 模型 / 安装 / 签名操作均为 0。未证明实际 Codex 兼容或启动成功，不改变真实许可、用量或冻结记录，也不为新的真实尝试提供授权。
