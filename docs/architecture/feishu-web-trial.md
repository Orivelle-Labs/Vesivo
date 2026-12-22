# 飞书 Web 授权与长连接试验

## 结论

保留桌面端现有 CLI 连接。本机试验走通了浏览器授权跳转、本人身份读取和断线补读的组合。尚不能确认线上应用能获取完整私聊目录、签发满足当前要求的绑定令牌，或以本人身份回复。试验没有访问真实账号，也没有发送入口。

[飞书网页版](https://www.feishu.cn/hc/zh-CN/articles/360040080753-使用飞书网页版)供人登录和使用。青雀的试验走开放平台的[授权码流程](https://open.feishu.cn/document/authentication-management/access-token/obtain-oauth-code)，不读取网页版登录态。浏览器只负责授权和返回一次性授权码。应用端完成 [PKCE 校验与令牌交换](https://open.feishu.cn/document/authentication-management/access-token/get-user-access-token)，核对租户、本人和实际授权后才允许读取。

[长连接](https://open.feishu.cn/document/ukTMukTMukTM/uYDNxYjL2QTM24iN0EjN/event-subscription-configure-/request-url-configuration-case)适用于企业自建应用，同一应用的多个客户端中只有一个收到某次推送。[接收消息事件](https://open.feishu.cn/document/server-docs/im-v1/message/events/receive)取决于机器人所在会话和已获权限，不能据此推断个人收件箱已完整覆盖。已选群的有效事件只触发一次提前补读，正文以[本人历史消息接口](https://open.feishu.cn/document/server-docs/im-v1/message/list)为准。私聊、未收到事件的群和断线期间的消息均保留按游标补读。

## 本地复现

项目的 Node.js 24 和现有 Rust 工具链即可运行。第二行用现有 Chrome 实际跟随模拟授权跳转，可通过 `VESIVO_UI_CHROME` 指定浏览器路径。

```sh
node --test test/phase4/web/feishu-web.test.mjs
VESIVO_WEB_BROWSER=1 node --test test/phase4/web/feishu-web.test.mjs
cargo test --locked --offline -p vesivo-worker web_trial
```

[试验客户端](../../tools/feishu-web/read-only.mjs)只接受带端口的 `http://127.0.0.1` 地址。应用、用户和密钥材料全部为合成数据或进程临时生成。授权请求只包含目录、消息只读、本人私聊和本人群聊四项权限。没有持久化凭据、消息正文或模型调用。试验不进入桌面应用构建。

[本地服务和断言](../../test/phase4/web/feishu-web.test.mjs)实际使用 HTTP 与 WebSocket。线上 SDK 的鉴权、二进制封包、心跳和重连没有接入，模拟服务发送的是 SDK 解码后的事件结构。[Rust 对照测试](../../crates/vesivo-worker/src/adapter/parse/web_trial.rs)用[相同样本](../../test/fixtures/feishu-web.json)核对生产 CLI 适配器生成的请求和解析结果，不运行真实 CLI。

| 检查 | 本地结果 |
| --- | --- |
| 登录 | 校验一次性状态、回调地址、PKCE 和请求签名。成功后浏览器跳转至不含授权参数的页面。拒绝过期、重复、错租户、缺权限或仅返回 Bearer 的授权。 |
| 只读对照 | 身份、分页目录、群免打扰、分页历史和已读状态共 10 个请求样本与 CLI 适配器相符。缺少目标私聊时直接判定覆盖不足。 |
| 事件与补读 | 5 帧中只有 1 帧引发补读。忽略重复、私聊、其他租户和未选群。断线后按会话补读，重叠窗口按消息 ID 去重，最终得到 3 条私聊和 2 条群消息，含本人引用回复和群内提及。已读、未读和未知分别保留。 |
| 失败处理 | 循环分页或混入其他会话时不推进游标。停止、拒绝访问或授权到期后不接受迟到结果，也不发起排队中的下一次读取。 |

## 仍缺少的线上证据

- [群列表文档](https://open.feishu.cn/document/server-docs/group/chat/list)说明结果不含单聊，[锁定版本 CLI](https://github.com/larksuite/cli/blob/v1.0.100/shortcuts/im/im_chat_list.go)在本人身份下支持 `types=p2p,group`。只有真实对照才能判断目录和翻页覆盖，不能用模拟成功替代。
- 试验要求服务端返回 [DPoP](https://www.rfc-editor.org/rfc/rfc9449.html) 绑定令牌。真实授权码流程是否支持同等绑定、续期、撤销和应用密钥保管仍需确认。不能把应用密钥放进前端资源，也不能降级到 Bearer。
- 试验未申请[本人回复](https://open.feishu.cn/document/server-docs/im-v1/message/reply)权限。即使将来只读对照通过，发送仍需单独授权和逐条确认，沿用现有回执核验与防重复机制。
