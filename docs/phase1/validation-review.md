# 第一阶段独立工程审查

审查者：子 agent C（验证与证据负责人）。C 未拥有或实现 CLI 适配器、SQLite 状态层、消息轮询/发送服务及主验证入口；审查基于主功能 worktree 集成后的实际源码，不能视为真实账号验收。

审查范围：`src/cli/adapter.js`、`src/state/store.js`、`src/messages/poller.js`、`src/messages/send-service.js`、`tools/phase1.mjs`，以及权限、运行、能力与交接文档。重点核对本人身份、固定调用范围、参数传递、配置隔离、授权边界、原子进度、未知发送结果、隐私输出和证据门槛。

当前结论：针对主功能 worktree 提交 `eefb9ca`，本轮发现的工程问题均已修复并复核，最后两项发送不确定性回归也已通过；独立工程审查通过。此结论只覆盖工程与离线行为，第一阶段真实验收仍未完成。真实本人授权、会话读写、隔离实测与轮询测量均未由本次审查执行。

## 发现与复核

|编号|级别|发现与影响|修复与回归|
|---|---|---|---|
|R01|P1|`privatePath` 曾允许 `.local/` 中指向仓库根的 symlink 通过检查；不存在的目标可能将私有数据写入可跟踪路径。|只允许“最近现存词法祖先就是 ROOT”的初次建目录情形；现存 symlink 回到 ROOT、越界或 dangling 均拒绝。`main-boundaries.test.mjs` 只创建项目内测试 link、从不写逃逸目标。已通过。|
|R02|P1|初次历史为保护端点减一秒、重叠未夹到许可下界，实际平台读取可能早于本人批准时间；事后过滤不能恢复读取授权。|所有 raw 请求 start 不早于批准起点；对端点语义只记录已知事实和模拟假设。状态层“初次/重叠 API 请求不早于许可”回归已添加并通过。|
|R03|P1|成功信封含真实消息 ID、其他消息字段不完整时，规范化失败会丢弃已返回 ID，未知结果无法优先按该 ID 回查。|保持 unknown 并私有持久化已返回 ID，仅只读回查核对后才能 verified。修复前跨层用例稳定失败；集成 A `af307c3`、B `1cbe09e` 后通过。|
|R04|P2|已派发写入的 `api/server_error` 被当作确定业务拒绝；服务端可能已执行写入，不能据此认定未发送。|写入 server_error/timeout 标 `resultUnknown=true`，保持不自动重试。模拟“平台先写入再报内部错误”的跨层用例修复前稳定失败；集成 A `861799a` 后通过。|
|R05|P2|主入口误用接收模型 `messageId`，而发送记录返回 `platformMessageId`；已 verified 的普通发送无法作为回复父消息。|统一使用发送记录字段，回复必须关联方案中已 verified 的普通发送；普通发送/回复的适配器→服务→回查跨层用例通过。|
|R06|P2|主入口丢失 `Result.meta` 的请求/分页/重试/延迟统计，并在会话读取失败后继续后续 cycle。|按明确字段白名单导出 meta、聚合列表请求数和延迟；失败立即终止，保留失败摘要与 stopReason。列表请求量不冒充 CLI 全部网络请求。已复核。|
|R07|P2|轮询未透传 AbortSignal；平台 Retry-After 大于本地等待上限时会提前重试。|在途信号透传；超过预算返回原错误与建议延迟，禁止提前重试。状态层两项专门回归已通过。|
|R08|P2|逐 Buffer chunk 独立 UTF-8 解码可能损坏跨 chunk 的中文/emoji，影响正文与回查。|流设置 UTF-8 decoder；字节上限按编码后长度计算。CLI 测试用真实子进程逐字节输出中文/emoji并通过。|
|R09|P2|读取许可曾缺少正整数历史边界、精确会话数组、有效/非未来日期与完整账号键约束。|拒绝缺失/非法时间、字符串子串式会话许可、跨账号许可复用；定向授权边界测试已通过。许可文件只是既有本人授权的记录，不能自行创建授权。|
|R10|P2|文档曾超出实现/证据描述官方严格开边界、编辑/撤回更新、root/thread 位置核对。|区分官方秒/毫秒说明与 fixture 开边界假设；已有消息保留首次 snapshot；本阶段核对 parentId，保留 root/thread 元数据但不声称已验收其位置。主文档已收紧。|

## 实际执行与证据范围

C 的独立定向命令（环境变量仅指定待审查 worktree，不改变 HOME/PATH/系统配置）：

```sh
VESIVO_REVIEW_ROOT="<主功能 worktree 的绝对路径>" node --test test/validation/main-boundaries.test.mjs test/validation/adapter-state-integration.test.mjs
```

合并后可直接：

```sh
node --test test/validation/main-boundaries.test.mjs test/validation/adapter-state-integration.test.mjs
```

`main-boundaries.test.mjs` 的 5 项覆盖许可日期、时间下界、账号与会话、精确方案 digest、路径与 symlink。`adapter-state-integration.test.mjs` 将真实生产 adapter 的 CLI 信封解析连接到生产 SQLite/轮询/发送代码，使用纯离线 raw-envelope 替身，覆盖基线/增量、本人发送与普通回复、回查、已知自身回流、已接受但响应丢失、不确定服务端错误和部分成功 receipt。它不启动真实飞书 CLI 请求、不连接租户、不触碰系统凭据。状态使用内存 SQLite；路径测试自建目录仅位于项目 `.local/` 并只清理自建目录。

初次执行后两项跨层发送用例确实失败：server_error 的 `resultUnknown` 为 false；partial receipt 的持久化 `platformMessageId` 为 null。最后修复集成后的定向执行 **9/9 通过，0 失败**。既有 CLI、状态、证据检查测试的完整执行结果由主 agent 的脱敏验收汇总关联，避免将夹具测试结果冒充真实租户证据。

## 保留限制

本审查没有授权真实账号、读取真实会话或发送消息。没有真实会话规模、请求总量、发现延迟、续期时长、实际 Keychain provider 或真实限流恢复结果可声称。源码核查不等于本机隔离实测，配置目录隔离也不等于共享凭据隔离。

创建时间轮询无法保证超过重叠窗口才可见的迟到消息、全部旧消息编辑/撤回或话题内部消息。平台一小时 UUID 窗口不能替代本地永久逻辑操作记录；没有确凿关联时 unknown 必须保留。普通发送与回复的验证上限是平台接受与回查一致，不能推断对方收到/已读。

`tools/acceptance.mjs --check` 只检查结构与报告约束；`--gate` 仍要求全部真实项目、实际测量与独立审查通过。第一阶段未满足这些门槛时，目标不能 complete，功能分支不能合并 develop。
