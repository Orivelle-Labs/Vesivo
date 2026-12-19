# 飞书统一账号精确导航修复

本变更只在 Feishu 后续导航 host 集合新增 `accounts.doubao.com`，沿用 HTTPS、无 userinfo、无非默认端口限制。默认 :443 按原 url::Url 语义规范化。初始 URL 校验、Codex、about:blank、popup、下载、权限与 incognito 均未改；不允许子域、其它豆包域或通配域。旧 `9a4bb8f` 的 build6 安装运行审阅及其收据保持原样。

依据分两类。Root 的唯一无参数匿名 WK 探针在既有飞书页面导航之后，记录到 main-frame 的 https accounts.doubao.com navigation 被旧策略拒绝，exactAboutBlank=false；收据摘要 `a3ff835003269f2844e531b7bc1acc6d7ef0dcd3a57db04b4ea415ebc1021c39` 已核对。该匿名记录没有 pathname、nonce 或账号，不能据此追认实际已失败授权的被拒目标。探针还额外拒绝表单/nil-target popup，并在 response 重判 host；它不等价于可见 Tauri 授权流程。

官方依据由 Root 公开 primary 检索提供，A 未重复联网：[飞书官方 applink 授权文档](https://open.feishu.cn/document/store-app-development/development-configuration/authenticate-and-authorize/integrate-via-applink)列明 accounts.doubao.com/open-apis/authen/v1/authorize；[隐私政策](https://www.feishu.cn/privacy?lang=zh)的统一账号相关条文由 Root 搜索索引核对（open 正文零行）；[官方登录帮助](https://www.feishu.cn/hc/zh-CN/articles/303520488692-%E7%99%BB%E5%BD%95%E5%92%8C%E9%80%80%E5%87%BA%E7%99%BB%E5%BD%95%E8%B4%A6%E5%8F%B7)包括豆包账号登录。[豆包域网络白名单说明](https://www.feishu.cn/hc/en-US/articles/393602061236-overview-of-allowlist-configuration-for-doubao-domains)仅为网络指引，不能转为 WebView 通配域许可。这里只采用已列明的一项精确认证 host。

锁定 Tauri2.12.3/runtime-wry2.12.5/Wry0.57.3 的 macOS navigation action 回调没有 main-frame 过滤，Tauri on_navigation 只交 URL；子 frame 也可能触发固定拒绝标题。本回调后续允许时不会主动清除该标题；当前 document host 不能当作被拒 target。单独 popup Deny 不设置该标题。本次不改这些回调语义或凭空放行 about:blank。

现有离线 CLT 环境首次只跑 lifecycle 定向组，4/4、0 failed/ignored、119 filtered；1 个新增表驱动目标和3个既有目标分别列明。覆盖 exact HTTPS/:443、非默认端口、userinfo、伪后缀/子域/其它豆包、HTTP、about/data/javascript/custom/file，以及 Codex 和 initial URL 仍拒绝新域。没有新依赖、GUI/SDK/真实数据、凭据或网络操作。

后续导航允许不等于本人登录完成：原 CLI app/scopes、DPoP、飞书 user_info 与相同本人主体核验仍须满足，额外应用/权限/条款变化应停给 owner。真实唯一流程已消耗，本修复不批准重试或任何额外真实流程。Root 另行负责新候选封装及修改后匿名验证；本记录不作实际连接成功或完整验收声明。源、首次日志摘要与观察归属见 `evidence/phase4/native/feishu-unified-account-navigation.json`。
