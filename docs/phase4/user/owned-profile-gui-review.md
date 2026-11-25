# 独立外部程序接入：GUI 定向复核

本次消费 A 固定契约 `eb9d66d82ee4245e9f8839fe7e2880906871f43b`，只实现前端、说明和合成测试，不改 shared/Rust。当前原封存 build2 源为 `3fa3382`，不满足新增的独立环境要求；本代码未构建、安装或通过真实 SDK 登录验收，不能把旧候选证据延用为新流程成功。

界面只在 Native/worker 明确给出保护就绪后启用独立操作，保护 ready 不等于登录成功。旧共享 profile、缺少新能力字段或旧 raw ready/readReady 均不能直接恢复外部动作。查看本地历史、暂停、拒绝和本应用范围的清除保留；账本、已用额度和未知冻结不由前端重置。Vesivo 自有逻辑身份与新 SDK profile 区分，同主体重新连接仍须 GUI 确认，不增加历史账户切换或“新额度从零”流程。

Codex 的 start/status/open/cancel 只传安装标识或同一 attemptId。公共登录结果严格为 5 键，不接收 URL、token 或 profile 路径；官方认证由 Native 受控窗口处理，不回退宿主浏览器。迟到 start 会请求取消其专用 attempt；模式、安装、profile/会话变化和取消使旧 proof/同意失效。停止未确认则此登录界面停用。登录 complete（包括取消时已先完成）不等于 ready，不自动 inspect/save/推理；仍须核对模型、Native builtin 规则 ID/版本/SHA，再明确同意保存。规则正文不复制到 UI。

说明区分三种存储：API 专用 Keychain；飞书自有文件 master + 加密凭据与软件 DPoP；Codex 自有 CODEX_HOME 的官方 file auth。软件 DPoP 未就绪不得退 Bearer，也不声称与 Secure Enclave 属性相同。model.delete 保留本应用自有 Codex 登录；clear/erase 才在停止确认后清本应用 SDK profile，不操作宿主凭据或撤销远端账号授权。备份可能含自有 SDK 文件登录，按敏感资料保管。

定向验证均为 Node 合成端口/内存 Vue、实际 SFC 脚本和模板，不启动浏览器、App、SDK、Keychain 或真实 profile：

- 首次 27/27：模型状态/草稿 12、飞书模板 4、模型脚本与模板 2、独立状态/登录竞态 9。
- 新增 profile/session 同意失效与测试编译器提取后，受影响 3/3；其中模型模板 2 项与前次重叠。
- 增加身份未确认时禁止补权，实际连接脚本 1/1（同一新增用例补充断言）。
- 使用与恢复模板 3/3，覆盖三种存储和宿主不复用说明。

共 31 个不同用例；不是一次 34 项全量运行，也不与 `3978cbf` 的 9 项模型 auth 回归累加。类型检查首次仅报本地 ready 回调被推为字面量 false，补显式 LoginOptions 类型后通过；最终 `vue-tsc --noEmit` 通过，首失败日志保留。旧 browser harness 仅更新合成能力字段并 syntax-check，未运行。CSS、定稿配色/五导航/侧栏/顶栏结构未改，没有声称新的浏览器视觉或原生认证兼容证据。

作者收据见 `evidence/phase4/ui/owned-profile-gui.json`。前端关闭入口不替代 Native/worker 的全进程隔离、主窗口 IPC 和凭据边界；这些由 A/B/主另审。本记录不提升任何真实验收项。
