# Codex 启动细分类非作者审查

C 只读审查 A 的固定源码 `803e87c6047f740106ba405e3d459ad17836d6d5`（基线 `5c5c6bee9fe9ac2993c26fb45925aaf2c5d93129`）及作者文档截点 `333555016b3d4d50b62aa57787b9c6e4f32a3eff`，本范围内0个未关闭实质问题。差异仅在 codex.rs：原四类诊断之外，为 configLoad 增加四个固定细类及一个聚合纯函数测试。C 未改产品源码、未重新执行测试或启动外部程序。

| 新类别 | 限定标记和官方来源 |
| --- | --- |
| managed_preferences_sync | 完整同步失败文本精确相等；macos.rs 136–147，经 application.rs 42–74 / application_network.rs 44–77 的错误传播。 |
| auth_policy | 完整“没有可用登录方式”错误精确相等；AuthConfig.validate 1310–1320，在 startup_config.rs 158–159 被调用。不是密钥错误或登录过期的泛化诊断。 |
| owned_home | home-dir/src/lib.rs 21–60 中读取/canonicalize固定前缀、points-to固定前缀加两种完整末尾，或固定 home 缺失文本；startup_config.rs 113 将错误交给 startup_error。 |
| instruction_file | core/config/mod.rs 4331–4337、4434–4440 调用 4998–5029 helper，两种文件的读取失败/为空包装；只有配置了相应路径才适用。 |

C 实际阅读并重算11份公开 primary 缓存的 Git blob / SHA-256，与固定 `581161ab41e643d942e1e1b5f561034060bf18e3` 的缓存 tree.json 及作者来源表匹配，未联网或读取实际 SDK。共同门槛仍是 error 对象、int64 code、固定配置消息前缀、对象 data、精确 reason=configLoad；不依据任意自由文本猜测新的类别。普通 I/O、解析、installation、credential 或任务 join 错误不被泛化成新类别；原 config_file_read、cloud_config、other 路径保持。新增分支只返回静态 NativeError(kind=unsupported)，没有输出、散列或持久化原文、路径、URL、token、ID、字段值或切片。

受管同步的源码可达链已闭合：CLI main.rs 1311–1325 的 one-shot 分支传默认 LoaderOverrides；startup_config.rs 122–130 进入 ConfigManager.load_managed_startup_config；ConfigManager 431–460、259–272、647–706 经 load_with_validation，在 ConfigBuilder 之前 refresh_application_network_policy。application.rs 的 macOS 默认 requirements override 为空时要求同步成功；false 的固定错误可传播回 startup_error/configLoad。Native 现有 --strict-config 和参数保留，未加入忽略策略或默认配置回退。这只证明条件性源码路径，不证明本次确有同步失败、存在 forced 配置，或任何特定 IPC/权限拒绝。当前两个指令文件参数仍指向 Vesivo scratch 的固定文件；分类本身不读这些文件、不打开宿主指令。

validate_startup_output 与基线逐字相同：任意顶层 error（含 null/畸形）仍立即失败，版本/shape/受管 requirements 拒绝不变。profile、参数、沙箱、机器策略、用途/身份核对、取消、登录及预算语义未改；不是重试、放行、修复权限或授权新的真实流程。

A 保存首批日志为4/4：1新增聚合纯函数/隐私用例 + 3既有分类/序列化隐私/fatal守卫用例，129 filtered，0 failed/ignored。内部11个标记 fixture、相似文本负例和门槛矩阵不另算用例，C未重跑。tested-source SHA `0fadd336ec509161f0e924942713f35fcd5676ac3c1f790dce22aaa5cba8d95d` 与最终源 SHA `2bf0c5a30581e1276fd937c9c5fcf78c7dec9635d3480b2bc6bb2783ddb06c5a` 不同；C已读完整差异，只有三组 import 顺序和一处旧 assert 排版恢复。测试后的分类块及新增测试块分别仍为 `c5b4199baec6584624da921820094f4ae1629260c98374a356e1f965770f0fbe`、`e798d8629700ad7b26e964ed934dc11a236f0d957b7b0cffc761edf66d6fe85d`，与实测源逐字一致，没有用排版变化虚称新执行。日志/块选择和来源摘要见 `evidence/phase4/ui/codex-startup-subclasses-independent.json`。

Root 的实际 build10 只留 config_load 固定提示、未留原 detail，原因仍未知。本审不证明故障已修、真实运行版本或当前外部二进制确由锁定源码构建，也不证明新的签名产物或 Codex 兼容通过。C 的 GUI/SDK/CFPrefs/Keychain/profile/实时DB/ps/网络/模型操作及测试执行均为0；没有改变任何真实许可、用量或冻结记录。
