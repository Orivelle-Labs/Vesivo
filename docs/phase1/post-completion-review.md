# 一期补充复核 · 回复授权到期

R15 涉及查询父消息期间授权到期的情形。[发送服务](../../src/messages/send-service.js)在异步查询返回后再次核对许可，避免沿用查询前的授权判断。

[到期边界回归](../../test/state/send.test.js)覆盖恰好到期和超过 1 毫秒两种情况。新增用例通过，离线检查从 90 项增至 91 项，全部通过。该轮没有新增真实 API 操作。结论见[一期验收](../../evidence/phase1/acceptance.json)的 `independent_review` 和 R15。
