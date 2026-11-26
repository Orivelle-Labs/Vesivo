# build5 窗口、单实例与退出收据独立审阅

限定审阅为 0 项未关闭实质问题。审阅绑定 Root 证据提交 `098efdc4d1d6fba34869cbd347086edfc2f78640`；指定公开收据、安装状态说明与 acceptance 文件均与该提交一致。A 只读既存记录，没有启动 App、执行 PS/SDK/网络/Keychain/数据库或重跑测试，GUI 与 OS 现场事实均属于 Root 实际观察。

公开窗口收据 SHA-256 为 `e4d15f50dde7deafd39f3df45132206d14eeb6879699dc7d756692aa66e9177b`。所引用六份项目私有 JSON 的实际摘要逐一匹配；候选 06 的公开 artifact 收据及冻结源 `fbfdfae1e7cbea59214407cfd5b3566f7caa5e94`、build5 的 Native/manifest/DMG 三摘要相符。本轮未重新核验 App/DMG 或签名。

记录内的关联一致：启动 spawn PID 等于原 Native PID，worker 的进程组等于其 PID；关窗后 Native/worker PID 与原启动记录相同，应用仍运行、可见窗口 0。另一同环境调用的 PID 区别于原 Native，退出码 0、无 signal，仍保留原 Native/worker 各 1；Root GUI 记录原窗口恢复。正常 GUI 退出后首次 inventory 尚见运行，随后 OS inventory 自有数为 0，最终 Native、worker、原 worker 进程组均为 0。没有退出后 AX 读取；这些是 Root 收据归属的观察，不是 A 独立现场复现。

Root GUI 同时记录暂停、代理关闭、启用策略 0、旧取消任务 1 和记忆 1。本轮授权、身份、模型及外部业务写入新增均为 0，模型上限仍为 8；历史模型 1 与未知冻结 11200 仅为保留账本说明，本轮及本次审阅未重做数据库或预算比较。当前追加飞书流程仍待授权。未读取默认 profile，亦不主张其内容未变。

整项 `lifecycle` 保持 `not_run` 且 sources 为空；本审阅不将三个已观察子项升级为整项验收。菜单栏专用菜单及点击恢复、完整接管、真实 sleep/wake 均未测；无可用 Codex 环境下的 API、真实连接/API/Codex 路径也不由本记录证明。

完整摘要、记录关联布尔值与观察归属见 `evidence/phase4/native/build5-window-lifecycle-review.json`。
