# Native 授权跳转脱敏诊断

源码固定 `0a231c3b3b7e5f3f3215774299e810d4e767ca07`，基线 `34a45b5e9c4db2c53c93235d63317622af43fb90`。本记录为作者实现及离线检查收据，非独立验收，也不证明真实授权路线已修复。

`connection.authDiagnostics` 仅接受空 JSON 对象，不要求 revision；现有可信 main/local origin、请求格式及退出校验后，Native 直接读取当前可信 worker 连接缓存绑定和内存分类，返回当前缓存 revision。不进入 worker RPC、native.bump、模型元数据、数据库、Keychain 或持久请求收据路径。

仅 Feishu 的原导航判定返回 false 时分类。固定六个顶层字段及五个 rejection 字段与 shared 契约一致；frame 恒为 `not_exposed`。未知 host 仅对 URL parser 的规范 host_str 本身作 SHA-256，原 URL、路径、query、fragment、userinfo、验证码、账号及 attempt/generation 均不进入返回结构或持久存储。首拒与最近拒绝各一条；u16 计数达到 65535 后饱和，countSaturated 与该最大值严格等价。

当前 owned attempt 与窗口 generation 双重校验。取消/销毁开始即停用回调，当前 attempt 的分类仍可读取；同窗口再次显示保留 generation，销毁后同 attempt 新建窗口保留计数但使用新 generation。新 attempt、取消独立配置接受或本地清除会丢弃旧分类；旧窗口标签不能用于新 attempt，旧 generation 的事件不能写记录或修改新窗口标题。现有导航/start URL 判定、Codex、popup/download/permission 及 incognito 策略保持原语义。

最少离线检查覆盖 5 个新增唯一用例（分类隐私、代次/取消/新准备、饱和计数、真实 Worker 缓存接线、空参协议）及 5 个既有边界用例（4 个导航/start URL、1 个可信 origin）。首次 auth_navigation 筛选 5/5；其余导航 3/3、origin 1/1。新协议例首次失败，发现 Serde 空结构接受空数组；仅对本 getter 显式限制空对象后定向 1/1 通过。首失败未覆盖，先前通过的状态未重跑，未将编译或包装计作新用例。

详细源码、首轮/修复 test binary、5 份日志摘要和命令在 `evidence/phase4/native/auth-navigation-diagnostics.json`。所有构建缓存、临时目录和合成 fixture 均位于项目内，Cargo offline/locked，CLT 仅以过程环境选择；没有 App、SDK、网络、真实账号、Keychain、签名或安装操作。不能追回 build6/build7 已退出窗口的旧目标，未知 host 摘要也不是允许新域名的依据。
