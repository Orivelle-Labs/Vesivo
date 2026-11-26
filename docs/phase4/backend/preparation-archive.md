# 本地准备归档修复

基于共同契约 `95a0665`，实现固定 `7c6f883`。只有本人明确选择当前已停止的 Vesivo 独立准备、expectedRevision/attemptId 匹配且没有任何已保存 config entry 时，才进入本地维护屏障。先停止并保持暂停/代理关闭，等待收敛，再从既有可信凭据通道内部分类。每段异步等待为 5 秒，完成后重新核对 epoch/revision/session/attempt 与文件状态。

只有严格可识别的 awaiting_browser 恢复项可以归档；created 或有效应用凭据应恢复，缺失、损坏、begin_started 和未知状态都拒绝。原安全项不修改、不删除，不输出 deviceCode/url/appSecret。归档只新增非敏感旧 attempt/session、状态和时间，远端结果固定 unknown；它不是远端未创建或撤销的证明。

仅解除当前准备标记，保留逻辑账号、profile 身份、activeKey、API/Codex 引用、任务/记忆/墓碑/消息账本、用量与 11200 冻结。下一次 Start 仍由本人另点，使用新 UUID；旧回调和旧成功 requestId 重放不能影响新 attempt。归档不发 HTTP/CLI/begin/revoke，不延长或重置真实调用许可。新增归档元数据在明确 eraseAll 时清除，普通归档及 clear-only 保留其历史语义。

新增 10 个唯一合成用例：首轮 9 个为 8 pass / 1 fail，失败是测试把新 Start 自己的 ephemeral URL 错误要求为 null；仅修正该期望后，与新补的 erase 元数据例一起定向 2/2。源码没有因这项测试期望更正而变化。另 4 个旧迁移/清理/created 恢复相关用例定向 4/4，不累计重叠、不重跑广泛历史集合。精确命令、首失败和增量日志摘要见[作者收据](../../../evidence/phase4/backend/preparation-archive.json)。本轮全为项目内合成数据、mock 安全项与注册响应；真实 Vault、SDK、网络和模型均为 0。实际签名 GUI 归档和新的真实准备仍由主串行按具体许可执行。

B 对 C 固定 `346e80d` 的 ConnectionDialog 及两份 UI 测试作独立源审：0 实质阻塞，未重跑作者 11 项 UI / typecheck。入口条件、同步清同意、当前 attempt 的显式提交、不自动 Start 及已取得结果可能拒绝的文案与后端相符；没有新增安全材料展示。见[非作者界面收据](../../../evidence/phase4/backend/independent-preparation-archive-ui.json)。A 对 B 的非作者后端审查另行关联，作者不自行盖独立章。
