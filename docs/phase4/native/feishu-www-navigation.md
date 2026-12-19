# 飞书 www 后续导航的精确增量

源码 `7e6fd88c554369868e82b5579c7e91199d42299f`，基线 `f2309872a168f2b91b448967a55faaa51481eb09`。生产变更只有 Feishu 后续 clean-HTTPS 精确集合新增 `www.feishu.cn` 一行；新增 1 个聚合原生用例。初始链接、Codex、trusted main/local IPC、凭据/端口、about、窗口隔离与 popup/download/permission、DPoP/应用/主体/scope 保护保持。诊断 schema v1 和分类表不扩展：分类表与允许列表承担不同用途，www 若因协议/凭据/端口被拒仍可归 other/hash。

Root 报告本次 build8 单条拒绝为 https/other/host、frame not_exposed，UI 仅显示 host 摘要前 12 位 `a640a9cc8fe0`。A 从官方文档明确列出的 host 作离线比较，候选 `www.feishu.cn` 的规范 host SHA-256 为 `a640a9cc8fe05b5a09909a69e10d77da9012c7e7d02e9fee113d02302ce32673`，前缀一致。完整实际摘要不可得，原始 target、path、frame 和本次 CLI 对该跳转的必需性仍未知；没有读取私有原 URL、追加 getter 或真实流程。

A 的可读 primary 支持来自搜索索引，不是网页正文：

- [官方 SAML 登录配置](https://www.feishu.cn/hc/zh-CN/articles/335787416164-%E7%AE%A1%E7%90%86%E5%91%98%E9%85%8D%E7%BD%AE-saml-2.0-sso-%E7%99%BB%E5%BD%95-%E4%BB%A5-google-workspace-idp-%E4%B8%BA%E4%BE%8B) 的实际索引短摘录列出 `ACS 网址：https://www.feishu.cn/suite/passport/authentication/idp/saml/call_back`；随后直接 open 为 0 可读行。它确认精确 host 的官方认证用途，不证明本次未知路径就是该 ACS。
- [官方邮箱登录 FAQ](https://www.feishu.cn/hc/zh-CN/articles/604638197917-%E9%82%AE%E7%AE%B1%E7%99%BB%E5%BD%95%E5%B8%B8%E8%A7%81%E9%97%AE%E9%A2%98) 的实际索引文字说明“企业成员登录飞书账号即可使用邮箱”，并列 `www.feishu.cn/mail`。A 未直接 open 此 FAQ；它也说明 www 承载账户业务，并非仅用于认证。

两个实际搜索批次的全部 query/domain filter、短支持文字及来源 URL 已保留在公开 JSON。索引摘录是本聊天 web 工具输出的短转录，没有下载正文或伪造 raw HTML 收据；Root 报告直接 open 空白/图片及 exact-ID 查询无结果，未称 Root 读到正文。后续查询可能不同，记录不保证搜索可复现。锁定官方 CLI 的 app_registration 只构造 ep.Open/page/cli，device_flow 使用服务端 verification_uri(_complete)，源码也不提供后续浏览器重定向图。

首轮 offline/locked Rust lifecycle 筛选 5/5：1 新用例 + 4 既有用例，124 filtered、0 ignored、0 failed。新例覆盖 HTTPS/443 规范化，HTTP/非默认端口/userinfo/子域/父域/伪后缀/相似 host/尾点拒绝，并确认 www 不能作为任一初始授权 URL 或 Codex 导航。首失败为空，没有重复已过诊断矩阵，也未把编译作新用例。

这是候选 host 的有界工程修复及作者离线收据；未执行 App/SDK/公开探针/OAuth、Keychain、身份/消息/模型/业务动作、签名或安装，未证明真实路线通过，未增加任何真实流程或权限额度。测试日志、源码和 binary 摘要在 `evidence/phase4/native/feishu-www-navigation.json`；独立审查由 B 负责。
