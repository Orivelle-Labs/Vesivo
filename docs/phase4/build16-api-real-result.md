# build16 API 准备阶段实测结果

2026-11-27，本人批准[固定计划](build16-next-api-acceptance-plan.md)，并[明确把全局模型累计上限改为14](build16-api-global-ceiling-amendment.md)。Root使用已安装build16启动1次，完成同一已有飞书连接恢复和内置本人核对各1次，OAuth0、完整90项scope及绑定保持。随后保存受控群关注和唯一读取grant；`scopes-ready`检查返回 `saved_expiry`，立即结束本轮，没有运行读取窗口、创建任务或发起API模型。

GUI曾显示关注期限为11:59，但失败检查快照中关注permission的 `expiresAtMs` 实际为null；新读取grant正确保存为11:59。不能用输入控件显示值或另一份grant推导关注期限已保存。Root连续点击了暂停和保存，没有在两步之间单独观察保存按钮状态；每次点击不自动等于保存处理器确已执行，现场时序仍有不确定性。本轮没有通过收窄恢复空期限，没有追加窗口或重试。首次错误及保存前像保留；没有把它写成API服务或密钥故障，也未证明本次WebKit到底触发了哪些输入事件。

Root撤销该未使用grant、恢复群暂停，保持全局暂停、代理关闭及旧策略撤销，通过设置“退出Vesivo”正常退出。清理后的最终关注期限已为11:59；它没有替换失败时null的快照，也未用于继续实测。精确本轮Native/worker为0，未发送signal、未退出后AX；主App退出码未知。3库33表中28表精确相同，Native7表及全部消息表保持；旧任务、模型、策略用量及9个旧grant保留。变更仅为client的grants、permissions、requests、settings、usage；新增1个grant最终已撤销，用量0，新增请求为connection.start 1、chats.update 3、reading.grant 1、reading.revoke 1。

完整冷备80项，6处权限收紧、2条固定vendor链接原样保留且不跟随；源/备份路径、类型、字节及链接目标相同，copy期间源未变，未重开备份DB。流程启动至冷备490720ms；失败检查快照至退出74156ms、至冷备117339ms，均在原30分钟流程和5分钟清理范围内。opaque认证字节的hash/copy不等于读取API密钥值。

实际新增读取窗口、分页、消息、任务、API回合、API取钥命令、独立凭据检查、记忆工具、Codex动作及外部写入均0。当前模型5/14，57833未知冻结完整保留；飞书13/13、身份23/24。此处身份计数是逻辑核对额度，不是全部底层HTTP数量。该次许可已消费关闭；剩余全局模型槽位和未用身份/模型回合不授予本轮重试。

此前build16本机读钥成功仍归单次检查；最后实际API模型请求仍是build13取钥等待超时，Codex最后仍是build11启动失败。当前完整API工具往返、Codex、首次用户/真实分发、完整0.3凭据升级、无兼容SDK环境及tray/真实sleep等缺口不提升。main、push/tag、上传和公开发布保持关闭。

本次Root诊断首次从归档目录导入模块时，相对依赖路径不成立，正文未执行；随后改从同SHA固定运行源导入，只分析已有保存快照，没有重做实测。原final-ledger-snapshot保留，关闭后仅校正当前连接identity为verified及本轮描述标签，不改任何预算、已用计数或冻结。

精确保存引用、失败与归属见[本次记录](../../evidence/phase4/build16-api-real-result.json)。期限保存链按实际SFC/Vue交互另行修复；源码回归不能代替修复后签名安装包的真实保存和API验收。
