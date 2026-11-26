# 精确飞书登录域与本地归档契约独立审查

审查固定源码 `95a06652a18ebc780b960aef522b52dd51d4612e` 的五文件差异，仅源码和已存在匿名探针收据；不重复作者的策略/协议测试，不执行探针或真实 SDK/授权/归档。本次未改产品源码或冻结 build3。

导航改动只向 Feishu 的 clean HTTPS 导航集合加入精确 `login.feishu.cn`。初始 URL 验证、Codex、其他子域、用户信息、非默认端口、file、loopback 和 `about:blank` 保护未改。无 `*.feishu.cn` 通配规则，也没有新增宿主浏览器 fallback。

操作作者执行的第一份无参数公开 `/page/cli` 探针中，实际 JSONL 首次拒绝为 `https`、`login.feishu.cn`、主 frame、非 `about:blank`；前面依次允许 open、accounts。第二份探针源码与第一份只有这一个 host 增量，源码摘要与收据一致。第二份实际 JSONL 中 open→accounts→login→accounts 均为主 frame、HTTPS、允许，随后记录 navigation-finished。两份 stdout 摘要及固定字段形状均已只读核对，均无无效行。它们是 Root 的执行，不是审查人重新执行。

补充一次无凭据公开 primary/TLS 核对：对 `https://accounts.feishu.cn/accounts/page/login` 的无参数 GET 返回 302，Location 的无 query 部分指向 `https://login.feishu.cn/accounts/trap`；对 login 域公开 login path 的独立 GET 也通过平台 CA 与 hostname 验证。两个 GET 不带 Cookie/Authorization，不跟随重定向，不执行 JS，不请求 SDK/device registration。缺少真实参数的响应不证明账户登录，但直接证明该精确 host 出现在官方 accounts 的公开重定向中且 TLS 当时有效。

当前公开页面 JS 也有未登录 `/page/cli` 调用登录 helper 的 primary 源码依据。该固定公开资产为 [app-8424c6f6.js](https://lf-package-cn.feishucdn.com/obj/feishu-static/lark/open/pages/js/app-8424c6f6.js)，已读摘要 `a124b80c945f339873f6c9584610f9f29388b75e7981ac813b0987f9ffa79b4e`。这与匿名探针相互支持，不把其他静态域名引用自动加入白名单。

Native 归档契约只接收 UUID attemptId 和显式 confirm=true，拒绝未知字段，并沿用所有 mutation 的 expectedRevision 要求及 connection 串行门。lib 仅在 worker 返回 ok 后把该方法纳入 Feishu 授权窗的确认关闭集合；模型/凭据全清分支仍只由 data.eraseAll、data.clearConfiguration 进入，archive 不在其中。该提交只定义接口和接线，尚不能证明后端恢复项分类、收敛、事务、秘密保留或迟到回调行为；这些需对 B 后续提交独立审查。

窄范围新增确定阻塞为 0。原真实带一次性参数尝试的被拒目标没有直接捕获；匿名前检的成功不代表本人登录、设备注册、完整 GUI 连接或新签名产物已经通过。没有访问原尝试参数、宿主配置、Keychain 或私有签名材料。新 process pool 也不被当成隔离证明；匿名探针的实际状态边界是 nonPersistent store，无窗口时序与可见 Tauri 仍有差异。
