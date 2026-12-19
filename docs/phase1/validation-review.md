# 一期审查 · 消息样本和回复资格

[一期验收](../../evidence/phase1/acceptance.json)共 28 项通过，包含真实操作、离线故障模拟和独立审查。审查依据为实现及公开的去标识记录，未独立读取私有原件。

| 实测环节 | 结果 |
| --- | --- |
| [私聊历史](../../evidence/phase1/message-read-20261123.json) | 8 页共 151 条基线，含 142 条文本、2 条富文本和 7 条图片元数据，产生 0 条候选回复。 |
| [增量观察](../../evidence/phase1/final-message-verification-20261123.json) | 两个会话、4 次列表请求、10 条新增记录。私聊 8 条中有 2 条获准测试消息和 6 条积压消息，普通群新增 2 条测试消息。 |
| [实际写入](../../evidence/phase1/real-write-20261123.json) | 私聊与普通群各发送一次、回复一次。回读核对了本人、目标、文本和回复的父消息关系。 |

R01 至 R14 已关闭，原[离线检查](../../evidence/phase1/offline-run.json)通过 90 项。R14 修正按消息来源判断回复资格的逻辑，[独立回归](../../test/state/reply-eligibility.test.js)通过 3 项。后续授权到期修正另见 [R15](post-completion-review.md)。
