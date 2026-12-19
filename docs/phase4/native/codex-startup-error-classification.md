# Codex 启动错误的固定脱敏分类

源码 `d20eb765ce2da83e6e1d34503fb221556ea10282`，基线 `a1a6292665d171564a4da203a93a697479f18a5f`，仅修改 codex.rs 及其中测试。本变更帮助下一次另获许可的启动失败定位类别，不修复或解释 Root 的实际 build9 首失败。该次仅留静态 GUI 错误，原 stdout/error 未持久化，具体 cause 仍未知；A 未读真实 profile/auth/token，也未重启 SDK。

官方锁定 `581161ab41e643d942e1e1b5f561034060bf18e3` 的 startup_config 成功对象只有 appServerVersion/configRequirements，失败才输出顶层 error；error:null 不是该官方成功结构。Native 仍拒绝每个顶层 error（包括 null/任意形状），旧版本/要求 shape/受管拒绝正文保留。只将可靠标记映射到现有 NativeError 的四条固定文案，kind 均为 unsupported，不扩 IPC：

|内部类别|保守识别条件|
|---|---|
|config_file_read|官方 code/message 结构与固定配置消息前缀、reason=configLoad，detail 还须以固定文件读取包装开头|
|config_load|同一结构/前缀与 reason=configLoad，不能再可靠细分|
|cloud_config|同一结构/前缀与 reason=cloudConfigBundle|
|other|其它、null、畸形、未识别标记，一律沿用原通用文案|

不声称所有配置错误都是 TOML 解析错误，也不把云配置类别解释为具体认证/网络原因。分类不输出或散列 message/detail/path/URL/字段值/ID/任意切片，不增加原值持久化。固定官方 JSONRPC schema、config_errors、startup_config 与 loader 文件均按 tree.json 的 Git blob 摘要核对；两个缺缓存的小源码文件仅从官方固定 raw 地址只读取回，未下载或执行 SDK。精确 URL、Git blob 和 SHA-256 在公开收据中。

源码排查确认 post-turn percentage=0 官方支持禁用，rollout trace 两个0在 Config::load直接保留，project_doc预算0保留并早退；没有改成正数或放宽任何预算。Root 报告的独立 config.toml 缺失在官方 loader 是正常空层。44 个字面 override 键、禁用 feature 名称及所核枚举存在于固定 schema；这些排除项仍不能定位实际失败，未验证全部跨字段或真实 OS I/O 条件。

最少 Rust 纯函数分类、canary NativeError 序列化、全部 top-level error/版本/受管 shape 守卫回归 3/3 首过（129 filtered）；既有 startup profile 合成回归 1/1 首过（131 filtered）。共 3 新唯一 + 1 既有，0 failed/ignored，首失败为空，不把内部矩阵/编译计作额外用例。旧 profile 回归只使用项目 fixture 生成配置，没有启动 Node/真实 CLI。未重复无关 Rust/UI 矩阵。

profile、命令参数、low、工具/取消、机器 policy、沙箱、身份/配置保护及额度保持；未执行 App/GUI、真实 CLI/probe/RPC/Keychain/账号/模型或安装。只有在新的具体计划获得许可后才能实际观察新文案，不用本离线结果补回已耗用尝试或宣称 Codex 兼容通过。作者日志、源码/测试 binary 摘要和边界见 `evidence/phase4/native/codex-startup-error-classification.json`，非作者审查由 C 另行记录。
