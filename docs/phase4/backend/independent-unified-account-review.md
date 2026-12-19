# 统一账号导航与指南的独立窄审

B 非作者只读审查 A `3c8c3957186cb5af810baf8403938a347bafd12d`（父 `9a4bb8f`）及 C `bfdc13312a0adab8f755fe0eaf0f78133d2099ab`（父 `4fe3`），未发现新增确定阻塞。本记录分支从 canonical commit `4722f266f066c4b5f43c1b351de2a9cf685187c8` 创建，仅增加后端审查资料。

A 的生产差异只为 Feishu 后续 clean HTTPS 导航增加精确 `accounts.doubao.com`，没有通配域名、子域或其他 Doubao 主机扩展。初始 URL、Codex、about:blank、popup、权限、下载、非持久会话、窗口/取消语义及后端 CLI/DPoP/身份确认链未改。显式 `:443` 经锁定 URL parser 规范化为默认端口；HTTP、其他端口、用户信息、近似域名和非 HTTPS 负例均在作者新增用例中。

已读并核对 A 的固定 lifecycle 与 Cargo.lock 摘要、作者收据和首次日志。作者执行为 4/4（1 新 + 3 旧）、0 失败/忽略、119 filtered；B 未重跑。锁定 Wry 对各 WKNavigationAction 调用同一 predicate，不提供 frame 给 Tauri 回调的既有语义未改变。拒绝标题不能证明主 frame 失败，最后允许的 accounts 页面也不是被拒 URL。

C 只改随包指南一个段落：解释官方统一账号名称仍须核对同一本人飞书身份及本次应用；新的条款、其他应用或额外权限交由本人审阅；页面打开不等于连接成功。原不沿用浏览器 Cookie、不自动回退、组织审批和返回核对要求保留，没有把旧失败、新补丁或匿名预检写成真实登录通过。

官方[飞书登录帮助](https://www.feishu.cn/hc/zh-CN/articles/303520488692-%E7%99%BB%E5%BD%95%E5%92%8C%E9%80%80%E5%87%BA%E7%99%BB%E5%BD%95%E8%B4%A6%E5%8F%B7)及[开放平台 OAuth 集成文档](https://open.feishu.cn/document/store-app-development/development-configuration/authenticate-and-authorize/integrate-via-applink)支持统一账号及这个官方认证 host 的用途。[企业网络说明](https://www.feishu.cn/hc/zh-CN/articles/393602061236-%E5%85%B3%E4%BA%8E%E9%85%8D%E7%BD%AE%E8%B1%86%E5%8C%85%E7%9B%B8%E5%85%B3%E5%9F%9F%E5%90%8D%E7%99%BD%E5%90%8D%E5%8D%95%E7%9A%84%E8%AF%B4%E6%98%8E)中的网络通配建议不等同 WebView 导航通配许可。B 先前只使用官方公开索引及无参数文档查证，直接打开的部分正文抓取为空；A 收据对 Root 来源和局限的标注正确，不冒称 A 再次联网或完整核读法律条文。

实际失败目标仍未知。Root 执行的匿名、无参数、无窗口探针出现了此 host 的主 frame 拒绝；B 本轮依据 Root 报告和 A 的作者记录，未重跑或重新核验该探针原件。它没有 pathname、真实 nonce、账号或授权状态，不能被映射为本次真实拒绝目标，也不足以凭空制定某一 OAuth 路径或 query/client_id 规则。当前精确 host 的最小补丁没有声称任何同站 client、应用或额外 scope 都获许可；真实流程仍需同一应用/主体、原范围和 DPoP/Feishu 身份核对。

Root 另执行了一次变更后无参数、无窗口匿名诊断。B 只读获准的六字段安全收据并核对摘要：exit0/30967ms，open→accounts.feishu→login.feishu→accounts.feishu 均为主 frame 允许，随后 soft-deadline/finished；没有 navigation-finished、accounts.doubao.com 或被拒导航。结论是路线未完成、结果不确定，不能因 exit0 或没有拒绝而称路线通过；没有重试，也不证明实际目标。

当前独立结论只关闭这两个固定差异的源码及作者离线来源审查。匿名诊断是 Root 的执行，不纳入 B 的执行；新签名产物、可见窗口、本人授权和完整连接仍未由本审查证明。本记录不批准任何未来真实运行或重试。精确摘要和角色归属见 `evidence/phase4/backend/independent-unified-account-review.json`。
