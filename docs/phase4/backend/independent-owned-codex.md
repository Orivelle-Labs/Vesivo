# Codex 独立运行目录：B 源审

独立评审固定 A `387965d3d4b2826733563ac2f227e425f190ce47`（实现 `7c858d4` 与未初始化 inspect 窄修 `00fdbd7`）。这是 B 对 A 的非作者源审，没有重新执行 A 的测试、真实 Codex、登录、应用、模型、Keychain 或网络操作。没有读取宿主配置、凭据、全局 AGENTS 或私有工作库。精确摘要及范围见 [独立收据](../../../evidence/phase4/backend/independent-owned-codex.json)。

已核 13 份固定源码摘要、10 份 run 日志摘要及 8 份首失败日志摘要，全部与作者记录匹配。不会把重叠的 25、3、1 项筛选相加，也不将首次 54 pass / 2 fail / 1 ignored 或 0-match 编译改成新全套通过。

实际读审覆盖 owned env_clear 与 cwd、File auth 最高 override、有效配置来源、SDK 正常安装标识 bootstrap 后的锁定、编译规则 singleton 与指纹、旧 saved needs_check 的早期拒绝、deny-default 路径/服务、Native model gate 串行、迟到登录 attempt、complete 在完整回收后发布，以及 clear / model.delete 的不同边界。模型 low、单动态工具决定、用量和主体/配置变更保护仍在。没有发现新的确定安全阻塞。

一条窄文案已交 A：初始化过的 signed_out inspect 分支仍说“请先在官方 Codex 中……登录”，应明确为“Vesivo 独立登录”，避免让用户操作宿主登录。主协调已用 `205e66302bc34719418148b1cb906371ddcc9785` 仅改这一条 reason 为“请先在 Vesivo 内完成独立 ChatGPT 登录……”。B 独立读取精确单行差异后关闭该项，没有自行改 A 源码或重复行为测试。

A 的合成 OS case 只证明其列明隔离条件，没有公网 DNS 或真实官方 SDK。新的真实 bootstrap、独立 GUI 登录、非持久认证窗兼容、TLS / DNS、真实模型及新签名候选仍须后续证据。固定截点所见退出只等 50ms 的 persistent-login 回收问题已交主协调及后续独立修复审查；本份不评价后续 shutdown 变更的完成状态。此源审也不替代主的最终产物或真实运行验收。
