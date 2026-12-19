本次为 B 对 Root build13 已结束执行及保存材料的有限非作者复核，不是 Native/Runtime 实现独立验收。批准计划全文 SHA256 `847c3634b9e539530218fe1eb98ccd417aaac7c341ba8bd56404a0b34cd8b429` 与算子一致；未发现新的未解释保存材料不一致。**API 验收失败，批准计划未完整满足**，不能因保存比较通过而提升为实测成功。

7 份保存快照均为 3 库 33 表且 schema 相同：21 表整表相同，12 表仅有本轮预期变化，Native 全程精确相同。完整账号、逻辑配置、owned profile 及 90 项 scope 保持；旧 calls/tasks/contexts/grants/requests/runs/usage 精确前缀保留，消息、记忆、baseline 保持，cursor 非递减。唯一窗口 1 页 0 消息，startGap 30073ms，策略激活晚于完成 52225ms；激活时原 policyId、usage 和 46165 冻结未重置，累计模型限 6、任务 2、工具 1、token 81920、120 秒及写入/跟进 0 保持。

唯一新 owner_gui 任务首次模型尝试 60047ms 后失败，固定诊断 `model_auth_credential_vault_call_timeout`；usage 为 known:false，新 reservation 11668，累计模型 5/8、未知冻结 57833。工具、第二回合、写入、Codex 动作均 0。该分类仅定位已审 Rust 的调用阶段/期限出口，不证明系统已接收请求、具体 Keychain 等待原因或网络报文；Owner 本轮提示报告仍缺，不能称未出现提示。新增 18 条产品请求全部 complete，方法计数与保存的逻辑 flow 12、identity 22 账本对应，未见新准备、OAuth 或模型重试入口。

明确偏差：Root GUI 曾显示有界关注时间，但保存 permission.expiry 在前、中、后均为 null，预检遗漏该项；读取 grant 与模型 policy 自身仍有最长 30 分钟期限。无法仅据源码候选路径确定是控件事件未提交还是回包覆盖，更不把它断言为已确认产品保存缺陷。最终已全局暂停、代理关闭、6 任务取消、策略及 9 grants 撤销、群暂停；退出后数据与 stopped 快照精确相同。正常 Q、自有 Native/worker/CLI 0 归 Root OS 观察，主 App 退出码未知。此清理不消除此前计划偏差。

Root 保存冷备结果为 79 项、6 处权限收紧、2 个固定链接不跟随、未重开备份 DB；B 仅核源码及结果 JSON，未读库存树或认证文件。复制/哈希包含 owned 不透明认证字节，不等于请求或解析 Keychain 值。SDK/Codex 0 按受控操作序列及精确 Native 行保持解释，不冒充全宿主 SDK 查询。

准备期 ps 权限失败、误继续 snapshot 后 ENOENT，以及错误协议预期 api 改为 openai-chat-completions 均保留，非真实重试；首协议源码明确为事后重建，不能当原执行文件字节。Root 报告私有 AX 输出含缓存无关会话名，B 未读或复述该输出。B 比较脚本一次语法笔误在执行前停止，修正后首次完整比较通过，记录留在工具 transcript。B 只读指定保存 JSON/算子及公开计划，未执行原算子、测试、UI、OS、SDK、Keychain、网络或签名，未读实时数据、冷备树或 auth；没有追加额度或重试许可。
