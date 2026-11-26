# build6 安装与待验收状态（2026-11-26截点）

2026-11-26。Vesivo 1.0.0/build6 已从最终自签名 DMG 安装到 `/Applications/Vesivo.app`，原 build5 App 和专用数据完整冷备保留。GUI 已显示 build6；随后一次获准的飞书连接因不支持的跳转而取消，正常退出后自有进程为 0。本文保留该 build6 现场截点，后续候选与修复验证另记。首发验收尚未闭合，未公开发布。

冻结源 `7bbc3afb243ba9adabf4ee963aef86a976e62b9d`，tree `83d40f4af41581557e4c130883a02c5cec54f6b1`。产物 `.local/phase4-self-signed/candidate-07/Vesivo-1.0.0-build6-arm64-self-signed.dmg`，SHA-256 `3d01c2c28fd6612143fb0c27f605660b5d6b55e7db86e452a7ecf8fe770c4844`。同一专用自签名身份、临时签名链清理及清理后严格校验通过；非作者实际只读挂载核对四签名、34文件/16目录、27运行资源/18 worker源、版本与指南许可证通过。未 Apple 公证，Gatekeeper 仍评估拒绝，不冒充默认保护首次打开通过。

本增量分开归档收敛的5秒与凭据分类的31秒上限，真实原生凭据桥仍为30秒；当前 attempt、CAS、严格分类和旧安全项保留不变。连接模态内显示安全错误，只有三条精确本地归档拒绝原因可透传，其他诊断继续使用通用提示。后端、界面及实际首失败数据保持的非作者审阅0阻塞。build6 已完成一次必要的本地归档复核并成功，原 build5 失败1次及旧恢复材料保留，旧准备的远端结果仍未知；此结果不确定旧 storage 失败的唯一根因，也不证明完整 API Key 读取往返。

build6 安装后首个已结束捕获区间中，Root GUI 观察为版本1.0.0/build6、全部活动暂停、代理关闭、启用政策0、旧取消任务1、记忆1；API 配置及 keyConfigured 仅为元数据，未证明密钥值读取或真实推理。Cmd-W 后应用及原 Native/worker 保留，但窗口库存缺失，visibleWindowCount=null，隐藏结果未证实。第二次同环境调用退出码0、无 signal，仍为原 Native/worker 各1，并恢复可见窗口；普通 GUI Cmd-Q 后自有进程0，退出后未作 App AX 读取。

该捕获区间的3库33表前后比较仅 client/settings 的 revision 非递减变化，其他表与设置保持；历史模型1回合、11200未知冻结、暂停及代理关闭均保留。安装前冷备仅将一个历史文件权限从0644收紧到0600，源权限未改。[A 的限定独立审阅](native/build6-installed-runtime-review.md)固定于 `9a4bb8f817a467e4b01073c95ece3b3a1007f011`，只读十份既存收据与捕获 JSON，范围内0实质问题；GUI/OS 事实归 Root 现场观察。此审不包含随后本地归档与真实飞书流程，也不证明完整升级 Keychain 往返或整个生命周期通过。

在上述区间之后，本人唯一已批的追加飞书流程于上海时间 **2026-11-26 10:07:51** 开始。独立认证窗口出现“不支持的跳转”，本人尚未登录、输入凭据或授权；Root 关闭窗口、在 GUI 取消同一 attempt，并正常退出，自有进程0。本次追加1次额度已用尽，不能自动另起流程。新增身份核对、消息窗口、模型、工具、Codex 检测/登录/核对及外部业务写入全部为0。

[公开失败证据](../../evidence/phase4/build6-feishu-navigation-failure.json)仅确认最后允许的文档域名为 `accounts.feishu.cn`；该次实际流程被拒绝的跳转目标及根因未知，不能将该域名当作被拒目标。取消后为 recovery_required/cancelled，界面提供同一准备的恢复入口；未证明恢复成功、服务端撤权或跳转问题已修复。详见[运行与跳转状态](user/build6-runtime-and-navigation-status.md)。

身份累计上限14、模型累计上限8、token停止阈值32768及11200未知冻结保持，不因上述记录产生新许可。首发、完整升级凭据/Keychain 往返、菜单栏/完整接管/睡眠唤醒、干净用户/真实分发、无可用 Codex 时的 API 与两条真实模型/工具路径均未闭合；较新 macOS 的关键路径仍未完整验证。macOS15 实测按本人决定移除，最低15声明保留。总[验收矩阵](../../evidence/phase4/acceptance.json)尚未闭合，完整 gate 尚未达成；必要验收关闭后才收口 main。公开上传、push/tag、Release 或渠道切换仍未授权。
