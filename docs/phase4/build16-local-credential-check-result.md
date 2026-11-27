# build16 单次本机凭据核对结果

2026-11-27。本人批准固定方案 `21b005bccb9f86543b1ddd02ee3aace05b07a671273128a8029328b578256b03` 并在暂停后恢复active；核对暂停期间无已开始流程后，Root只启动1次已安装build16、点击1次核对按钮。先显示waiting；本人报告“已看到并由本人处理”钥匙串提示后，GUI返回：**“本次已读取已保存密钥；尚未验证 API 连通、密钥有效性或模型权限。”** 没有Stop、保存密钥、固定测试或模型请求。具体提示程序/项目/按钮、本人选择是否被系统记住均未知，Root没有代点提示或输入凭据。

本次确认当前保存API项在该已签名Native正常路径下可读。它不证明API服务连通、密钥有效性、模型权限、旧build13超时根因或全部OS调用/耗时。此前build15的stopped结果和首红回归保留；取消用途修复的13个离线目标及C源码审查仍归原来源，不冒充本次多次实测。实际源仍是build16冻结 `1281fcc84f903900fdcb7d5e9a28aac83bb02dc2`，Native/manifest/DMG字节未改，没有新构建。

Root通过设置“退出Vesivo”正常退出，精确本轮Native/worker组为0；主App退出码未知，未退出后AX。启动至完整冷备199613ms，小于300000ms上限。3库33表：30张非settings表逐行相同，Native检查completed与worker native.bump complete各新增1行且同ID，旧审计行保留；settings仅revision增加。6取消任务、全部撤销策略、9撤销读取许可、群暂停、全局暂停/off、unverified身份/complete OAuth、模型5/8及57833未知冻结保持。

完整冷备79项，6处权限收紧、2条固定vendor链接不跟随，源/备份路径、类型、字节与链接目标一致，copy期间源未变，未重开备份DB。opaque认证字节的hash/copy不等于读取其凭据值。8份源与方案归档在prepare后、flow/App启动前完成，未补造prepare之前的归档时间。

B对Root保存执行材料的[有限非作者复核](upgrade/build16-credential-check-execution-review.md)无实质问题。保存比较实际2次：首次工具输出截断、结果未知；必要恢复只比较同一保存快照并先落最小收据，不累计为新目标。GUI、本人提示报告、OS退出与库存/冷备事实分别保留Root归属，B未重演现场。精确固定引用见[本次证据](../../evidence/phase4/build16-local-credential-check-real.json)。

本次单次许可已消费并关闭，没有重试或追加模型授权。逻辑凭据测试阶段7→8，不代表测量了全部OS查询；模型仍5、飞书12、身份22、构建CLI smoke累计16、外部写入0。API最后仍是build13失败，Codex最后是build11 managed_preferences_sync失败；完整凭据升级、真实首次用户/分发、无兼容SDK环境、tray/sleep和原首发缺口未提升。

下一步是[build16 API工具实测提案](build16-next-api-acceptance-plan.md)，其新增飞书恢复、身份、上下文、模型及上限9均待本人另行批准；本次读取成功不授予这些动作。初始[build16安装记录](build16-installed-status.md)及原8份安装收据保留原截点字节，当前结果以本页和当前矩阵为准。main、push/tag、上传及公开发布继续关闭，完整目标尚未完成。
