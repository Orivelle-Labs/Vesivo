# 验证方法与结果依据

先按实际变更选择最少检查。当前行为以源码为准，历史 gate 验证的是其冻结报告，不能据此跳过新候选检查。用户操作见[使用指南](../phase4/user/guide.md)，发行范围见[当前候选](../phase4/release-candidate.md)。

## 按变更选择检查

| 范围              | 必要检查                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------- |
| 文档              | 本地路径、标题锚点、图片、脚本引用及 `git diff --check`；随包指南和工具固定输入核对原字节   |
| CLI/消息与状态    | `npm test`，区分官方契约、模拟服务、状态和验收验证器                                        |
| 客户端/连接/IPC   | `npm run typecheck`、`npm run build`、`npm run test:client`，页面与原生边界按受影响路径补验 |
| 代理/任务/记忆    | `npm run test:agent`，重点核对身份、策略、预算、未知结果、并发、接管与恢复                  |
| 分发/凭据/升级/UI | `npm run test:release` 加对应 Rust 测试；真实系统与原生组件结果另行记录                     |
| 真实业务          | 当次明确账户、会话、资料、模型、费用和停止条件；不沿用历史许可或重复已付费/写入操作         |

脚本定义见 [package.json](../../package.json)，Rust 和构建环境见[开发指南](../development/build-and-release.md)。常规测试不能替代真实 Feishu、模型、系统 Vault、原生菜单、睡眠或正式安装包。

## 门禁输入与原始回执

`evidence/` 中的原始 JSON 是既有验证器读取的输入，其路径命名和字段由历史 schema 定义。保留实际结果、失败和未知状态，不改写回执来匹配新说法；其中的源路径及摘要描述当时输入，不作为现行文档导航。已被后续状态覆盖的整份 history 快照清理，独有业务/故障收据继续保留。

历史门禁入口：

```sh
node tools/acceptance.mjs --gate
node tools/phase2/acceptance.mjs --gate
node tools/phase3/acceptance.mjs --gate
node tools/phase4/acceptance.mjs --check
```

前三项分别验证一期至三期冻结证据；第四项检查当前四期结构与拥有的结果。四期 `--gate` 还要访问确切封存产物并核对真实签名，不在缺少产物的普通源码工作区声称已通过，也不使用新包替换历史字节。

旧门禁直接引用的 Markdown 保留既有路径，其历史范围在页面开头明确。保留它们是为了可执行验证器与有用的结果依据，不作为未完成计划或新的真实操作授权：

| 拥有范围           | 依据                                                                                                                                                                                                   |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 一期接口与复核     | [接口交接](../phase1/handoff.md)、[验证审查](../phase1/validation-review.md)、[完成后复核](../phase1/post-completion-review.md)                                                                        |
| 二期条件性验收     | [范围与固定条件](../phase2/acceptance.md)、[独立审查](../phase2/review.md)、[完成后复核](../phase2/post-completion-review.md)                                                                          |
| 三期本机模型与业务 | [Codex 决策](../phase3/adr-002-local-codex.md)、[真实计划的已结束范围](../phase3/real-acceptance-plan.md)、[当时交接](../phase3/local-codex-handoff.md)、[Codex 审查](../phase3/local-codex-review.md) |
| 三期最终判断       | [独立审查](../phase3/review.md)、[完成后复核](../phase3/post-completion-review.md)、[完成审计](../phase3/completion-audit.md)                                                                          |
| 四期签名与当前候选 | [自签名范围决定](../phase4/adr-002-self-signed-distribution.md)、[候选与验证范围](../phase4/release-candidate.md)                                                                                      |

## 关键结果与未测范围

当前 build27 的 API、Codex 工具回合、代表性数据/凭据升级、同用户软件清理重装及依赖不可用模拟，按[候选说明](../phase4/release-candidate.md)的范围区分。真实模型与飞书旧许可已结束，现有未知冻结保持；历史用量、故障和失败不因文档整理而重置。

实机安装/签名、自签名单应用批准、Apple 公证和公开下载分别判断。当前自签名受控范围并不证明 Apple 默认信任；物理睡眠、菜单暂停双向切换、全新用户或组织组合及 macOS15 未经本轮实测的部分继续保留其范围。

旧计划已由现行专题替代。故障描述保留能影响判断的原因、结果和组件边界，清理逐轮重复命令、临时节点、旧额度与失效“下一步”；需要新的真实验证时重新定义范围，不通过查找旧稿继续执行。
