# Candidate-05 build4：非作者实际静态核对

C 对 Root 签名封装的最终 DMG 执行一次静态核对，首次通过。使用固定源 `8000904bf4e0347bd430bd9fc6d607c97171aa23` 的原严格检查器，正常 macOS 工具权限；先核 DMG 摘要/签名，再只读挂载至 C 项目临时目录。未执行内部 App、Node/CLI 或 Codex，未安装、重签、读取 SDK 登录/数据库或修改 Keychain、信任及系统设置。

绑定来源为 source `8000904bf4e0347bd430bd9fc6d607c97171aa23`、tree `25d156ada20a3ba1b9c1c6027a48534b39dfa998`、artifact receipt SHA `0f219d521032a32fb88244f2b092f76a71286fce84f4d2921229f831e09d67e7`。实际核对摘要：

| 项目 | SHA-256 |
| --- | --- |
| Native | `112b52983552dcfd2545c74376d31404303284ce3025a872d17138c045e5f223` |
| 内嵌/独立 manifest | `b5449eabd0ce38e7f7b57e13c970a182b0bfa97310ee6d99c1dbbdbb66c2d6f4` |
| 最终 DMG | `7a11a6d2144fa6783d00649dfcbc5acc74bddccaa69ebaadb55d239db3876cc8` |
| Guide | `3dcf0609f1d41a7f5a772cb3adaba306193d271b00ff3288b8328499bdc0a0c4` |
| Notices | `7ee5399b8bab900093df1bb0806cd6521b15b9ba4259fa36506571313fd3d7f4` |

只读挂载内 App 由 inspectApp 默认严格路径核对：外层 App、Node、CLI 三个真实签名，以及 DMG 签名均通过且 errors 为空；实际嵌入证书精确匹配原 SHA-256/SHA-1 pin。Node 仅有 allow-jit，App/CLI/DMG 无额外 entitlement；前三者保持 Hardened Runtime。完整 34 文件/16 目录、27 项资源与封存清单相等；候选目录 App 与 DMG 内 App 的文件/目录 inventory 也相等。18 份 worker 逐字对照固定 Git 源，而非只信活动工作树；检查器与相关配置、Guide 也与固定 Git 对照。

容器根部精确为 App、固定指向 `/Applications` 的链接和三份说明，说明摘要均匹配。Info.plist 为 1.0.0/build4、arm64、`app.vesivo.client`，最低 15.0 是声明；这没有证明 macOS15 实测。Guide 与固定源相同，Notices 与既定通知摘要相同，本次不重新作许可证法律结论。原始 artifact 与 DMG 在检查结束前再次确认摘要未变。

只挂载一次、卸载一次；detach 返回 0，挂载点设备号确认已回到父文件系统。原始一次执行收据 SHA `1092641796401593b0bc4d9e75db3f092d63cef6e0b75b103501dfe638fe6b3c` 保留在 C `.local/phase4-build4-installer-review/candidate-05-static-01/receipt`，首输出日志及执行脚本摘要与公开收据关联。没有重复原 13 个破坏副本测试、工程回归、Gatekeeper 评估或原生运行。

Root artifact 仍为 `self_signed_sealed_acceptance_pending`、未 Apple 公证、未公开发布；Gatekeeper exit3 是 Root 原观察，C 未重跑。C 独立于本次签名封装作者，但曾贡献产品 GUI/模型错误处理，本记录不是对其自身源码的独立审查。静态核对不替代 GUI、真实账号/模型、干净用户、安装升级或生命周期验收，不直接提升那些矩阵项。范围内 0 个静态产物阻塞；公开摘要与签名/文件映射见 `evidence/phase4/ui/candidate-05-independent-static.json`。

后续处置：Root 因 B 新确认的已存配置恢复产品路径缺口决定不安装 build4，准备 build5/candidate-06。该缺口没有在本次字节/签名静态核对中被执行或证明通过；build4 的包及本次首收据保留。后续包须用其新 source/manifest/native/DMG 重新作有界静态核对，不重复检查当前不变的 build4，也不把本次 0 静态阻塞写为产品发行完成。
