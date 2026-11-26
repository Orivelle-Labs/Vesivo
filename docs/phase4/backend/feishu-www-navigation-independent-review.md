# 飞书 www 后续导航的独立审查

B 非作者审查，基线 `f2309872`；A 产品源码 `7e6fd88c`、作者记录 `b4d43503`，C 指南 `8cacd58b`。范围内未发现确定阻塞。详细来源摘要与限定数据比较在 `evidence/phase4/backend/feishu-www-navigation-independent.json`；未运行 App、SDK、公开探针、系统查询或测试，没有签名或安装。

生产差异只有 Feishu 后续 clean-HTTPS 集合新增精确 `www.feishu.cn`。移除该行和新增聚合测试后，整个 lifecycle 文件与基线逐字节相同。初始链接、Codex、remote IPC、当前 attempt/generation、无痕、popup/download/permission 和其它协议保护保持；没有扩大身份、应用、scope 或 DPoP 许可。新测试覆盖 HTTPS/默认 443 正例以及 HTTP、非默认端口、userinfo、子父域、伪后缀、近似名和尾点负例，且 www 不能作为初始授权 URL 或进入 Codex。作者首轮 5/5 是 1 新唯一用例和 4 既有边界，124 filtered、0 ignored、0 failed；源码、日志及作者收据摘要均匹配，B 没有重复执行。

官方用途依据有明确取得方式。B 实际查询批次包含 `"335787416164" site:feishu.cn` 和 `site:open.feishu.cn "www.feishu.cn/suite/passport" OAuth`，得到[飞书专业服务团队文章的搜索索引摘录](https://open.feishu.cn/community/articles/7271149634339569666)。短支持文字为“如果是Feishu，且通过管理后台接入，写入：https://www.feishu.cn”，同一索引列有 www 的 SAML ACS 地址及官网登录入口。随后直接打开该文章只有图片；帮助页 335787416164 只有标题、无可读正文，后续精确 OAuth 查询无结果。未下载或冻结网页正文，不能把这份索引摘录写成 Root 或 B 取得完整页面或真实 CLI 重定向的证据。A 自己的 SAML/邮箱索引来源另归其作者记录，不冒充 B 独立读取正文。

B 离线计算候选规范 host 的 SHA-256，与实际 UI 所留前 12 位一致。实际完整摘要未保存，原 target、path、frame 和此动作对本次 OAuth 的必需性均未知；该域也不是认证专用域。官方认证用途与前缀对应足以支持这一精确后续来源增量，不能证明实际路线已修复，更不将文档里的 Google、Keycloak 或其它 IdP 纳入允许范围。C 的单句仅说明官网登录入口，继续要求本人核对同一身份、应用和访问范围，保留条款/额外权限、页面打开不等于完成及窗口限制，没有承诺真实成功。

另在内存中独立比较 Root 明确授权的 6 份 build8 第一流程保存材料，没有读取现场数据库或输出私有行、键后缀及安全值。3 库 33 表的数据库键、userVersion、表集合及已填行列集合保持；仅 client requests/settings 与 native pending_credentials 变化。requests 52→56 的旧精确前缀保留，新 4 条按归档/start/open/cancel 完成；归档旧精确前缀加 1，匹配旧 stopped attempt/session/config/OAuth，stage 为 awaiting_browser、远端 outcome unknown；pending 3→4，旧行精确保留，新行对应当前 cancelled attempt。其它表和设置精确相等，逻辑 configInstance/activeKey、暂停/代理关、模型 1、11200 冻结、任务 1 保持。没有比较 DDL、索引、trigger，备份文件本身的核对仍归 Root prepared 收据。

第一 CmdQ 在派发前中止、后来正常退出与 OS 自有进程 0 均来自 Root 保存观察；App 退出码仍未知，B 没有亲验 GUI/OS。保存诊断只证明 1 次 getter、1 次 HTTPS/other/host 拒绝、first=latest、frame 不提供，不能定位原 URL。新许可各 3 次已用各 1，累计归档 4/流程 6，尚余各 2；原身份已用 12、模型 1 及冻结不重置。此 build8 失败后的保持结果不提升为新候选的运行通过，也不授予新的真实操作。后续仍需具体签封产物及既有授权范围内的实际观察。
