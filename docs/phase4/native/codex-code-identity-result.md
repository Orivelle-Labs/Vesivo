# 单次只读代码身份核对完成

2026-11-30。已按本人批准使用清空继承环境及项目内 HOME／临时目录读取固定 Codex 代码一次；约 3,883 ms 内完成，描述符与路径元数据稳定，完整收据绑定通过。摘要为 `e1c3d034b7fd295d160d6ab412357f9c54241c8ed7a2a861f4730b8a4dd88ddb`，298,503,808 bytes。这是该时间点的文件身份，不保证后续未更新；实际 SDK／版本进程、登录／模型、系统偏好、日志、飞书及宿主配置读写均 0。

8 个有界嵌入版本提示中包含 `0.171.0-alpha.13.2`，输出明确 ambiguous／truncated／mayBeDependencyVersion，不能作为运行版本。只读检查已结束，逻辑 Codex 准备累计 10→11；模型仍 16/18，已报 6,310、未知冻结 135,166，未清零或返还。实际材料与边界见[结果](../../../evidence/phase4/codex-code-identity-result.json)、[有限非作者保存材料复核](../../../evidence/phase4/codex-code-identity-result-review.json)，后者 0 open，未重读安装代码。

随后只下载／检查官方固定提交的公开源码，未运行或修改 SDK。官方[版本发布](https://github.com/openai/codex/releases/tag/rust-v0.171.0-alpha.13.2)指向 `ad9d659a8491fc5169a00dcf7b7e6ca8a87adf69`；7 个点名启动／配置文件与旧 581 提交字节相同，Cargo 单文件仅版本字面量不同。官方 compare 返回分叉关系及其它协议、指令加载相关变化，不能将选定文件相同升级为整个新版本兼容，也没有建立本机 e1c3 二进制与该源码构建的关联。

生产版本门槛仍精确为 `0.171.0-alpha.13`。生产代码的二进制摘要是动态 fingerprint，并非全局硬编码旧 3b 摘要白名单；新摘要使旧 saved／ready proof 绑定不可直接复用，但仅凭摘要变化不能断言新程序一定不兼容。最后实际 SDK 启动仍是 build11 的 `managed_preferences_sync`。下一步的[隔离启动观测工具](codex-current-startup-observation-status.md)已完成离线准备与限定源审，仍待[新方案](codex-current-startup-observation-plan.md)的批准；不自动改产品版本锁定或重发旧流程，完整首发及 main 收口仍未完成。
