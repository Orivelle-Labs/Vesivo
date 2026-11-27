# build16 当前安装与待验项

2026-11-27。1.0.0/build16已安装到 `/Applications/Vesivo.app` 并完成本地升级、设置界面和正常退出子项。冻结source `1281fcc84f903900fdcb7d5e9a28aac83bb02dc2`、tree `9c1955026ed24ffff6ce3516e6487ad87b52c581`。Native SHA256 `3c49d3a3aa94db80295509a00bfe0d4056d28f2937b544abda0e006603e32ad4`，manifest `1fe9616fb5cbc0e36f768917d9d7cd880ab6aa1b27a93647ff0ed3ed55585804`；candidate-17最终DMG SHA256 `8bce917284f3d65fbfeac5ee7e268f9cbcc6c56d3f1239eb5087059cb29b0a0c`。

人工检查被自身审计snapshot误取消的问题已修复，首红和13个相关离线绿例保留，C非作者源码复核无未关闭实质问题。A仅独立核Root封包，严格签名、双证书pin、完整清单和一次只读挂载闭合；B核本地升级算子和精确绑定。实际安装从该DMG复制、严格核stage并原子保留旧15 App，安装挂载已释放。自签名、未公证、Gatekeeper实际exit3拒绝的状态不提升。

Root实际观察About16、暂停/off、6项任务计数和1条记忆、原保存API元数据、核对按钮及说明。没有点击凭据检查、固定测试、保存、连接或启用代理。两次CmdQ工具调用都在派发前中止，中间AX无变化；随后点击设置“退出Vesivo”，经 `app.quit → graceful_quit` 正常退出，自有Native/worker组为0。此次只确认设置按钮退出，未取得本版CmdQ、tray恢复或真实睡眠通过证据；主App退出码未知，未退出后查询AX，也未全面盘点系统弹窗。

关闭后3库33表中32张非settings表逐行精确，包括Native全部7表；settings仅revision增加。6取消任务、全部停用撤销策略、9撤销读取许可、群暂停、unverified身份/complete OAuth、5次模型和57833未知冻结保持。完整冷备79项，6处权限收紧、2个固定vendor链接保留且不跟随，路径/类型/字节/链接目标相同，copy期间源未变，未重开备份DB。自有opaque认证字节的hash/copy不是Keychain读取。旧15 App与所有历史冷备保留。

**build16真实密钥读取尚未执行。** build15唯一获准检查仍是 `unconfirmed/stopped`，许可已消费关闭；源码修复不返还该许可，也不证明旧API超时、OS进入/返回或系统提示的根因。下一次仅按[build16单次本机核对计划](build16-single-local-credential-check-plan.md)向本人申请，模型/工具/飞书/身份/Codex/外部写入新增均0；成功也不自动追加API实测。

API最后实测仍为build13取钥等待超时，Codex最后为build11 `managed_preferences_sync` 失败。模型5/8、未知冻结57833、飞书12/12、身份22/22保持；3个总模型余额不足两条各2个新回合，未用回合不授予重试。干净真实macOS用户及真实下载默认保护首次打开、首次配置用户连接、API无兼容SDK环境、完整代表性0.3凭据升级、tray/真实sleep及两模型工具闭环仍未完成。macOS15实际测试按本人决定移除，最低15.0仅声明保留。

本轮具体范围与来源见[升级计划](build16-local-upgrade-plan.md)、[源码记录](local-credential-cancellation-purpose-status.md)和当前[验收矩阵](../../evidence/phase4/acceptance.json)。main、push/tag、上传与公开发布继续关闭，整体首发目标未完成。
