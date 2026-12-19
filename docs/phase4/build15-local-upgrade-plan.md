# build15 本地升级范围

2026-11-27。沿本人已批准的同一 App、受控数据和专用证书升级范围，准备14→15；本计划不授予真实凭据读取或新服务调用。目标为 `/Applications/Vesivo.app`，受控数据仅项目私有 `.local/phase4-acceptance/api-codex-data`，不导入默认用户目录或宿主 SDK 配置。

旧14 Native SHA256 `2f296556fbc57fd27d8e042daf247fb669e23d6217fbe12979b7808f0b9faa44`。前像使用已正常关闭14的三库33表快照、完整79项冷备及源/备份库存；执行前重核当前数据与冷备字节。原副本和历史全部保留，不回滚数据、不退款未知冻结。若安装版本、数据、原停机状态或库存发生变化，在替换前停止。

新候选 source `2e32847330581bd42d6d8e3eda9da1e0ad8ae539`、tree `9ec00b5645df365e9038868ba048fe50d849e6b2`，1.0.0/build15，candidate-16。最终DMG SHA256 `02e282d3b29a01137670e66d10b11fb5645a735aeaf0314023d8e289e8f95deb`，Native `5b81e5d35a54fa6c902810086ad921200c02024e4c447f50879aa35d04bcb595`，manifest `44a8415548ec8218cb5869335b08b602c746913ad1f56e6adf03a94fcbf7ff73`。A的[有限非作者产物核对](native/build15-artifact-independent-review.md)通过，4 strict及唯一只读挂载均闭合，本次挂载0；A是Native作者，仅独立核Root封包，B负责新增源码审查。没有Apple公证，Gatekeeper仍实际exit3拒绝，不改信任或隔离属性。

安装从该DMG只读挂载复制到唯一暂存 App，按最终manifest及完整文件清单严格核对；再次核已停机/前像后，将旧14原子保留为 `.local/phase4-acceptance/owned-build15-upgrade/installed-build14.app`，再替换目标。若第二次rename失败，仅在新App尚未进入、目标不存在时恢复旧App；finally卸载并确认本次挂载已释放，不覆盖已有备份或失败记录。

一次受控启动显式使用原数据与普通 Native 环境，外部程序仍限既有 Vesivo-owned profiles，无额外父沙箱、宿主配置回退或身份恢复。仅观察 About为15、暂停/off、历史任务、保存模型元数据，以及新本机核对按钮和说明的可见性；**不点击“检查已保存密钥读取”、固定测试、保存模型、连接、授权或代理启用**。随后正常CmdQ，以本轮PID/自有worker进程组及安装路径核收敛，不做退出后可能重启App的AX查询。

关闭后只读比较三库33表，Native7表与所有非settings行必须保持；settings仅允许revision非递减及同语义序列化，原unverified身份和固定恢复提示保持。任务6项取消、全部策略及9读取许可撤销、群暂停、全局暂停/代理关闭、模型5次和未知冻结57833保持。再保存完整冷备，保留链接而不跟随，核路径/类型/字节/链接目标及权限不扩张，不重开备份数据库。

私有算子为 `owned-build15-upgrade.mjs`、`install-build15.mjs`、`launch-build15-lifecycle.mjs`、`observe-build15-normal-quit.mjs` 和 `backup-build15-local-checks.mjs`，执行前固定摘要、产物/前像绑定并作有限非作者技术预检。预检不是本人授权，实际安装权限来自既有同目标升级范围。首失败原样保留，只修受影响准备问题，不新增真实调用或挪用未用回合。

本轮恢复/身份/模型/工具/业务写入新增0；累计飞书12/12、身份22/22、模型5/8、未知冻结57833不变。新构建CLI版本smoke仅单列一次构建程序检查。菜单恢复/真实睡眠、全新用户、代表性0.3完整凭据升级和API/Codex闭环等原缺口保留，不重跑14已做且未受影响的单实例/关窗/二进制恢复子项。main、push/tag、上传及公开发布均不执行。真实单次凭据读取待确切安装结果和计划可审阅后另获本人批准。
