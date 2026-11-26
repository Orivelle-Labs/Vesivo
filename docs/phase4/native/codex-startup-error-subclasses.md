# Codex 启动错误的四个安全细分类

代码提交 `803e87c6047f740106ba405e3d459ad17836d6d5`，基线 `5c5c6bee9fe9ac2993c26fb45925aaf2c5d93129`。仅改 Native 启动错误分类及同文件纯函数测试，原四类映射、结构门槛和所有拒绝守卫保持。

本次 Root 实际 build10 只取得静态 `config_load` 提示，未保留原始错误。A 未读取真实错误、profile 或认证材料；以下是固定官方源码可达性与分类依据，不是实际原因确认，也不证明外部程序的运行版本或兼容成功。

| 新类别 | 官方固定标记 | 固定提示 |
| --- | --- | --- |
| `managed_preferences_sync` | 同步失败完整文本相等 | 本机 Codex 受管偏好同步未通过，未启动会话。 |
| `auth_policy` | 没有可用登录方式的完整文本相等 | 本机 Codex 认证策略检查未通过，未启动会话。 |
| `owned_home` | CODEX_HOME 读取/canonicalize 固定前缀；points-to 固定前缀与两种完整末尾；固定 home 缺失文本 | 本机 Codex 独立数据目录检查未通过，未启动会话。 |
| `instruction_file` | 两类指令文件读取失败/为空的四个固定前缀 | 本机 Codex 启动指令文件检查未通过，未启动会话。 |

每类都先要求原官方整数 code、message 前缀、对象 data 和精确 `reason=configLoad`。不输出、持久化或散列 provider 的原文、路径、URL、token、ID、字段值或任意切片。普通 I/O、解析、managed 任务 join 及不匹配文本继续用原 `config_load`；未知/畸形结构继续用原 other。所有顶层 error（包括 null/任意形状）仍失败，版本/受管要求守卫函数与基线逐字一致。

固定官方提交为 `581161ab41e643d942e1e1b5f561034060bf18e3`，公开收据列出各源文件 Git blob、SHA-256、URL 和位置。新取得的文件仅为不可变官方公开源码，按既有 tree.json 的 blob 核对，未下载或执行 SDK。

可达链已闭合：CLI 的 [print-startup 分支](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/cli/src/main.rs#L1311-L1325) 使用默认 LoaderOverrides；[ConfigManager](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/app-server/src/config_manager.rs#L669-L706) 在构造完整 Config 前刷新应用策略；[本地 application requirements](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/application.rs#L42-L74) 在 macOS 默认 override 下要求 CFPreferences 同步成功；[同步返回失败](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/macos.rs#L136-L147)的固定错误传播至 startup_error/configLoad。该条件性路径可以早于指令文件读取；它不能证明本次同步确曾失败、失败来自哪个 IPC、或本机存在 forced 配置。普通 forced=false/null 读取返回 None 与同步要求是不同路径，本轮未查询任何真实状态。

[AuthConfig.validate](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/login/src/auth/manager.rs#L1310-L1320) 的确切错误可以单列认证策略；同文件初始普通 File auth-load 错误被 `.ok().flatten()` 吸收，不增加泛化凭据错误归因。[目录 resolver](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/utils/home-dir/src/lib.rs#L21-L60) 与 [指令文件 helper](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/core/src/config/mod.rs#L4998-L5029) 提供另外两类固定标记。installation_id 初始化在正常 app-server 路径，本次 one-shot print-startup 不进入该路径，未编造 installation 类别。

最少定向 Rust 批次首轮 `4/4`：1 新增聚合纯函数用例（内部 11 个标记 fixture、相似文本负例、门槛与隐私 canary），加 3 个受影响既有分类/序列化隐私/启动 fatal 守卫回归；129 filtered，0 failed/ignored，首失败为空。内部矩阵、编译及旧通过记录不重复累计。未重复不受影响的 profile 或全套 Rust/UI 测试。

测试后只恢复 rustfmt 误触的无关 import 顺序和一处旧测试排版；收据保留 tested-source、最终源与两个精确代码块摘要，分类及新增测试块逐字一致，未发生行为更改或重跑。公开来源和原始重定向日志/测试 binary 摘要见 `evidence/phase4/native/codex-startup-error-subclasses.json`。

未执行真实 SDK/CFPrefs/Keychain/profile/DB/App/GUI/账号/模型；profile、沙箱、机器策略、支持目标、登录权限及预算均未修改。非作者结论由 C 独立记录；本作者收据不替代新签名产物、真实启动或新的具体操作许可。
