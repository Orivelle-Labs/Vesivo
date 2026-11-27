# build15 单次本机凭据核对结果

2026-11-27。本人明确批准后，仅执行一次设置页“检查已保存密钥读取”。实际GUI返回固定 `unconfirmed/stopped`：“本次已停止等待密钥读取；这不表示底层系统调用已经结束。未发送模型请求。”**未确认密钥可读。** 没有点击Stop、固定模型测试、保存模型、恢复飞书或启用代理；该次许可已消费并关闭，不重试或退款。原[计划](build15-single-local-credential-check-plan.md)的待批措辞保留为提议截点，不再代表尚有未用许可。

实际运行仍为1.0.0/build15，冻结源 `2e32847330581bd42d6d8e3eda9da1e0ad8ae539`、Native `5b81e5d35a54fa6c902810086ad921200c02024e4c447f50879aa35d04bcb595`。原受控数据、普通Native环境、子程序独立profiles及暂停/off保持。一次启动至新冷备152552ms，少于5分钟；点击及随后AX返回工具耗时4.546s，不是Native或OS调用耗时。正常CmdQ后 `2026-11-27T00:31:33.495Z` 按本轮PID/worker进程组及安装路径核自有0，主App退出码未知，没有退出后AX查询。

三库33表中30个非settings表逐行不变；仅Native收据新增一条 `model.credential.check/failed`，worker请求新增一条 `native.bump/complete`，两者ID一致，旧审计行保持；settings只revision增长。模型5次、未知冻结57833、6任务取消、9读取许可撤销、全部策略撤销和群暂停保持，连接仍unverified/complete。新完整冷备79项、6处权限收紧、2固定vendor链接不跟随，路径/类型/字节/链接目标相同、复制期间源不变，未重开备份库。不透明自有认证文件的库存哈希/复制不是Keychain接口读回。

本次计为1个明确批准的逻辑凭据检查阶段，不是模型回合，也不是已测得的OS调用次数。Native及worker各一条审计只证明对应本机命令，不证明Security已进入、返回或提示出现；没有全面系统弹窗盘点或本人提示报告。最多一次 `get_for_inference` 是源码上界，不能把它写成实际读取已完成。

已确认本机接线缺陷：正常 `native.bump`的state/回包snapshot在等待方采纳前进入 `Worker::update_credential_context`；paused、agent off、身份未verified等生产推理失格条件会调用全取消，人工检查又绑定同一generation，因而自身审计就足以令它Stopped。此前离线audit只返回ok，漏掉实际snapshot回调。A与Root的源码结论解释这条正常路径，不代替本次实际阶段trace，更不解释旧build13 API钥匙串超时的系统根因。

下一步仅按[用途取消边界计划](local-credential-cancellation-purpose-plan.md)做真实snapshot处理路径的离线红绿复现和最小修复：分离人工检查与生产推理generation，保留生产资格、显式暂停/维护/配置、sleep/quit/worker stop与全部lease/期限/指纹保护。不通过启用代理或恢复身份凑过，不再使用本次许可实读。

全部结果及归属见[脱敏收据](../../evidence/phase4/build15-local-credential-check-real.json)和[保存执行复核](upgrade/build15-credential-check-execution-review.md)。远程模型、工具、飞书/OAuth/身份、Codex及业务写入新增0；累计模型5/8、未知冻结57833、飞书12/12、身份22/22保持。API最后真实13失败、Codex最后真实11失败，首次使用、完整升级、生命周期等原首发缺口继续保留；main、push/tag、上传和公开发布未执行。
