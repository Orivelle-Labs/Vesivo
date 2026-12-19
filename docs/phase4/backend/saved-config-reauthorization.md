# 已保存内部配置的本地恢复

基线 `8000904bf4e0347bd430bd9fc6d607c97171aa23`；初次实现 `8dcbd42acdf4a0f2ef7c41f476e5b62e8f5be85c`，pending OAuth 组合守卫增量 `cc62d8136ef3dc2defad9d9b3b07234db3b6326f`。本增量只改 `src/client/connection.mjs`、`src/client/service.mjs` 和一份新增合成测试，不改 Native、共享 IPC、GUI、版本、已封存产物或真实数据。

## 问题与结果

锁定 CLI 的非交互 `config init` 先保存内部配置，再执行探测（官方 `cmd/config/init.go:354-400`）。配置已经落盘后取消，或 Vesivo 删除冗余 `created` 恢复安全项失败，都可能让本地连接保持 `recovery_required`。原 restore 在文件存在时只核 DPoP 与身份；尚无用户 OAuth 时，身份失败不会将配置状态改为 `ready`，而现有 GUI 只在 `ready` 显示重新授权按钮。

当前未完成准备的 restore 现在只在本机核对已有内部配置，成功后发布 `ready + needs_authorization + unverified`。它不解析安全项内容，不调用 CLI、注册 begin/poll、OAuth、身份核验或网络。`readReady`、发送和自主执行不因此成立；账号逻辑标识、活动账户、历史、用量与冻结保持。`ready` 在此仅指本应用内部配置格式可用，不证明安全项可解析、本人已授权或 DPoP 已就绪。

本人下一次单独点击既有“重新授权此独立连接”按钮，才会核对并设置 `required` DPoP、执行一次 OAuth，再按原链核验身份并要求本人确认。设置失败停止，不降为 Bearer。本修复没有增加自动点击或新授权入口。

## 配置与恢复边界

- 配置通过既有固定路径、`O_NOFOLLOW | O_NONBLOCK`、普通文件、本人 UID、单链接、无 group/other 权限和 256 KiB 上限读取。仅接受一个 `vesivo` 应用、Feishu 品牌、已知字段及锁定官方类型，以及 `{source:"keychain",id:"appsecret:<同一appId>"}` 引用；不会解析或读取引用指向的安全项。该官方标签也用于 owned Darwin 加密文件后端，不代表访问宿主 Keychain。
- 本地证明允许合法未设置、preferred 或其他已知 DPoP 策略；真正的 `required` 门仍在本人显式重授权时执行。坏 JSON、partial、未知字段/类型、明文或其他来源的安全项、错误引用、其他应用、symlink/hardlink、宽权限等均拒绝，不新建或重置配置。
- 后端私有持久标记绑定稳定的应用名称、appId、品牌及安全项引用摘要。标记不进入 snapshot 或 agent context；DPoP 策略与合法 OAuth 用户元数据不进入摘要，因此正常写回、取消和重启不会使它自行失配。再次显式授权前以及 DPoP 核对后都复核该绑定，配置丢失或替换不会落回 config init 或新的注册 begin。
- 标记只在当前 epoch/session 的 OAuth 后身份核验成功时清除。未完成、失败、取消和迟到结果不清标记。任何此类标记都直接拒绝准备归档，即使文件已经丢失，避免归档解除 attempt 后错误地进入新准备。
- 本地恢复保留 attempt 和旧安全项，不声称冗余项已删除。原 Provisioner 删除失败路径保持；之后真实身份成立时的可选冗余项清理仍沿原逻辑，失败不丢连接或冒称已删除。损坏/未知配置只停止并保留材料。
- 请求沿用 expectedRevision；本地核对返回后再次检查 revision、epoch、session、attempt 和取消信号。旧结果不能发布 ready、接入下一准备或清其标记。
- pending OAuth 的 `connection.complete` 同样先核同一配置、核 required、再次核配置，再执行原 completion；成功返回后先复核配置才 apply。身份 await 返回后，还须核当前同一配置及身份结果的 appId，才能清标记。内部 appId 仅用于该比较，不进入 snapshot、agent context 或日志。丢失、替换或迟到的结果不进入下一阶段。

官方依据均来自既有缓存的公开锁定源码 `ac22a60a23d66c37d43a7ec6d9e99b99a4320356`：`internal/core/config.go:40-49`、`secret.go:15-19`、`secret_resolve.go:44-52`、`strict_mode.go:7-12`、`dpop_mode.go:10-18` 及 `cmd/config/init.go:270-276,354-400`。缓存/归档一致性来源沿用 `evidence/phase4/backend/owned-external-runtime.json`，没有重新宣称远端下载认证。

## 有界验证

新增 **10 个独特用例**，按增量执行而非重复整套：首 8 项 8/8；补齐可选类型边界后只复验坏配置组和一个含合法可选字段的显式授权正例 2/2（与首 8 重叠）；第 9 项 marker/配置丢失/awaiting 恢复项的归档组合例 1/1；最后第 10 项 pending completion/identity 组合例 1/1。该新增组合内有 7 种场景：正常完成、完成前丢失/错误引用、required 写回中替换、completion 返回中替换、identity await 中替换及身份结果的 appId 不同，不将变体另计用例。另有最低历史回归 3/3：无文件的 `created` 恢复、required DPoP 和 FIFO 拒绝。首轮及后续均无失败；不将重叠轮次累加为独特用例，也不称在最终状态重新全跑 10+3。

覆盖包括真实产品 Provisioner 路由的合成删除失败与取消落盘窗口、全部合成业务行和 native.sqlite 模型引用保留、11200 未知冻结、CAS/取消/迟到结果、拒绝配置丢失或替换后 fallback、新的显式授权仅 OAuth/身份链以及 DPoP 失败停止。所有 CLI、注册服务、凭据和身份结果均为项目内替身；真实 SDK、Vault/Keychain、账号、HTTP、模型、App 安装或运行操作均为 0。

精确命令、日志和最终源摘要见 `evidence/phase4/backend/saved-config-reauthorization.json`。A 的非作者源审另行记录，本作者收据不自行盖独立通过章。真实候选恢复/本人授权仍须由主协调按最终产物及具体范围串行核验，离线结果不替代实际连接或模型验收。
