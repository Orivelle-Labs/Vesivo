# 本地准备归档：B 源码与作者收据独立审查

固定实现为 `7c6f8837dfd4f4e3bdeadf99fb51f372ca15a218`，父提交为已审 Native/IPC 契约 `95a06652a18ebc780b960aef522b52dd51d4612e`。B 的作者文档/收据固定于 `e725e5389a1d35a02db5e972b59f471f282a2653`，产品源码未因测试期望修正而变化。本审查只读三份产品源、新测试及作者现有日志；没有运行测试、SDK、Vault 或真实归档。

归档入口要求当前 owned profile 实例、明确同意、精确 attempt、未验证且停止的 recovery_required 准备，并以 lstat 拒绝任何已保存 config entry，包括 broken symlink。schema 拒绝额外字段并要求 mutation CAS。maintenance 在等待期间阻止新外部 mutation，stop 使旧 epoch 失效，随后保持暂停和代理关闭。

settle 和可信恢复项 get/classify 分别有 5 秒等待上限；未收敛、残留 task/controller/connectionTask 均失败，保留原准备。分类只在内部检查字符串 payload：任何有效应用凭据优先判为 created，必须恢复；只有完整、有限且官方 URL 的 awaiting_browser 可以归档，begin_started、缺失、损坏及未知状态拒绝。payload 不返回、记录、修改或删除。等待超时后的晚到纯分类结果也没有状态提交入口。

每次 await 后以及事务内都复核 epoch、revision、session、attempt、资格及 config 缺失。事务只保存非敏感归档元数据和下一份 connection 标记；旧安全项保留，业务行、逻辑账号/实例、模型 API/Codex 引用与 11200 冻结不清零。新 Start 必须另行操作并使用新 UUID。旧回调的 epoch/session guard 阻止其写入新准备；旧成功归档 requestId 在存在新 attempt 时返回 conflict，因而不会让 Native 以成功回复关闭新认证窗。普通配置清理保留归档元数据，仅明确 eraseAll 新增删除它。

作者测试来源逐项核对：首轮 9 例为 8 pass/1 fail，失败是第九例错误期待“新 Start 的 ephemeral 为 null”；修正为旧回调不能改变新 ephemeral，并仅重验该例，加上第十个 erase 隐私用例，2/2 通过。覆盖 10 个独特新增例，不把 9+2 算为 11；另四个既有相关回归 4/4。四份源和三份日志摘要全部与作者收据一致；这些是作者执行，审查人没有重跑。

窄范围确定实质问题为 0。该结论不证明真实 Keychain 读取、签名 GUI 归档、SDK 回收或新本人连接成功，也不批准再次 begin 或恢复真实调用额度。API/Codex 保留结论来自源码和合成引用/文件摘要断言，不扩大为真实凭据可用性。新的候选构建、安装及实际操作仍由主按独立计划推进。
