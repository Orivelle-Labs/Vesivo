# Codex 强制机器策略：只查元数据，存在即停用

源码固定为 `889087b001a4f4f187686e3e39d9f20da48adcb9`，基线为 `79b2aee503cd58f49beca3546b314947ef079519`。本修复没有改变独立 profile、来源锁、子进程沙箱、登录模式、模型或用量规则。

锁定官方 Codex `581161ab41e643d942e1e1b5f561034060bf18e3` 在 Unix 将 `/etc/codex/requirements.toml` 作为强制要求，将 `/etc/codex/managed_config.toml` 的审批/沙箱字段转为强制要求。两者仅在真正 `NotFound` 时视为缺失，其他 I/O 错误失败。macOS 还读取 `com.openai.codex` 的 forced `config_toml_base64`、`requirements_toml_base64`；普通非 forced 偏好不能成为管理员约束。主机配置隔离不能把这些来源的不可读伪装成无要求。

新守卫在 Native 父进程只查固定文件元数据，以及上述两个 forced 布尔值。`/private`、`/private/etc` 必须是实际目录；`/etc` 只接受目录或指向 `private/etc`、`/private/etc` 的系统别名。两种固定策略根的链接、异常类型及元数据错误均拒绝；两份强制文件的任何类型存在（含 broken symlink、特殊文件）均拒绝。没有打开、解析、哈希或复制策略正文，也没有读取普通 `config.toml` 默认值。

MDM 只调用公开 `CFPreferencesAppValueIsForced`，不调用 `CopyAppValue`、`AppSynchronize`，不解析或搜索主机 plist。该公开 API 只有 Boolean 返回值，没有独立的服务/传输错误通道：本修复不声称可以识别所有平台服务故障，也不把子进程被拒绝 CFPrefs 后的 false 当作无策略证明。检测只发生在未套用子进程策略的 Native 父进程。平台返回 forced 或守卫可以观测到的未知状态时，固定返回 `unsupported`；错误不带路径、值或策略内容。

入口覆盖：

- `CodexRuntime::prepare_home` 在创建 owned 目录前检查；`bootstrap_owned` 的首个动作就是调用该入口，首次正常 SDK 安装标识生成也不能绕过。
- `inspect` 在未初始化登录的提前返回前检查。
- `checked_preflight` 在旧指纹错误转换前检查；`verify`、`run` 均经此入口。常规 `preflight` 也调用 `prepare_home`，保存 proof 及回合后的复核继续生效。
- 拒绝时清除本 Runtime 的 proof/ready 并取消其 jobs；检测只是二进制元数据枚举，不启动 SDK，保持原行为。

`Guard::native` 是生产与测试编译版的默认构造，没有 `cfg(test)` 全局放行。协议 fixture 显式注入 synthetic missing/unforced；负例显式注入 synthetic managed/错误结果。新守卫提供的 Probe 接口只有元数据、系统别名目标和 forced 布尔值，不能提供配置正文。

本轮仅执行必要离线目标：新增纯守卫 5/5、新增真实入口合成例 2/2，以及受影响的既有正常 preflight 1/1，均首轮通过。三个输出分别保存在项目 `.local/codex-policy-*.log` 并由公开 JSON 绑定摘要。入口例断言 SDK spawn count 为零；未查询本机策略文件或 forced 状态，未运行真实 SDK、登录、网络、Keychain、App 或 GUI。没有将这组结果写成实际受管机器或 SDK 兼容验收。

官方固定来源：

- [强制来源与系统 requirements 读错语义](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/mod.rs)
- [Unix managed 路径与仅 NotFound 缺失](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/layer_io.rs)
- [forced domain、精确键和非 forced 排除](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/macos.rs)
- [独立于用户/项目配置的要求组合](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/config/src/loader/managed_requirements.rs)
