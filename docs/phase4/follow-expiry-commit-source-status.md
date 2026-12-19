# 关注期限提交边界修复

已确认的源码缺口是：datetime-local原先只经input事件更新Vue草稿，保存函数又只读取该草稿。实际控件已提交值而input未同步时，暂停回包可能恢复旧值，显式保存可提交null。实际SFC、Vue原生v-model和Pinia的合成回归在旧源码上首红1例；修复后11个不同目标通过（5新增、6既有），typecheck通过。首红与最终用例重叠，不累计为第12个目标；替身DOM、Toggle和IPC不等于WebKit实测。

修复在change、同会话刷新及update/save边界捕获实际控件值。即时暂停仍只提交已保存期限，未保存草稿保留到独立的显式保存；合法空值仍可保存null，不完整原生日期阻止保存并清除旧成功提示。确认快照、会话/账号/编辑代次保护保持，没有增加默认期限或放宽后端及实测门禁。后端原本已原值保存非null期限，无需修改。

C作者源提交为 `7cfa1660c3ac9d2474fd952da332293c2edf1890`，仅页面及对应测试；Root集成为 `e40fdba`。B对固定两文件和作者原始日志的[非作者源审](upgrade/build16-follow-expiry-commit-review.md)为0实质问题，未重跑作者测试。

[build16实际流程](build16-api-real-result.md)的失败检查确实保存了null，但没有WebKit事件或每次点击处理器的完整轨迹，不能据此断定现场唯一原因就是上述源码缺口。清理后期限正确不抹去首次失败，也不重开已关闭许可。已安装build16尚不含此修复；签名产物、安装后的真实保存和API工具往返仍需各自证据。源码修复不授权新飞书、模型或Keychain动作，main及公开发布保持关闭。

固定源、原始红绿日志与检查归属见[源码记录](../../evidence/phase4/follow-expiry-commit-source.json)。
