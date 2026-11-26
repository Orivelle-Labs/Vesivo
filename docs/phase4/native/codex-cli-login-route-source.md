# 锁定 Codex 官方登录入口的静态核对

只核固定提交 `581161ab41e643d942e1e1b5f561034060bf18e3`，没有执行SDK、CFPreferences、登录或模型。Root从官方仓库补齐两份缺失文本，Git blob与已有锁定tree一致；A提供Native作者源码说明，不作为独立运行验收。

Native当前先做startup检查，再初始化与发起登录（`codex_login.rs:61–110,150–190`）。已有managed_preferences_sync失败不能被改写成“已发起OAuth后失败”或已证initialize RPC失败。

官方CLI的browser/device-code确有独立分支，但均先加载配置，并可能先走远程配置认证。仅换入口不构成绕过管理检查的证据。[官方登录包装源码](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/cli/src/login.rs#L212)

CLI配置链会读取管理要求；这不等于已经证明它必经app-server的同一个同步门槛。旧缓存缺少layer_io模块，远程配置分支亦须区别；不能声称CLI实际同样失败。后续app-server的强制管理同步仍须通过，其来源链见[既有启动错误来源记录](../../../evidence/phase4/native/codex-startup-error-subclasses.json)的configManager、applicationNetwork、applicationRequirements与macosPreferences。当前没有证据充分的替代登录修复，未改流程或申请重试。

本记录只关闭来源不完整导致的过度推断，不读取宿主配置、不关闭管理策略，不增加原检测/登录额度。原build11实测失败、build13未重试的状态保持。精确缓存及摘要见[来源记录](../../../evidence/phase4/native/codex-cli-login-route-source.json)。
