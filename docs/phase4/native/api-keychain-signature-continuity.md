# API 钥匙串问题：签名连续性有限核对

2026-11-27。Root 只读对照初始 API 配置验收绑定的 build2 与当前 build14 的项目封存 App。两份保存产物记录的自签证书 pins 相同。Root 报告 `codesign -d -r-` 各自 exit0，整理的规范化指定要求文本相同：

```text
designated => identifier "app.vesivo.client" and certificate leaf = H"1792602f2178cc07189c060407dca3cfde703e79"
```

证书 SHA256 为 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`。两个冻结提交中的 `selfSignedArguments` 函数相同，均显式传入指定要求。所读 Native 全文件摘要分别与各自已保存产物相符；新旧二进制不同是版本事实，不能把全文件摘要当成实际测得的 CDHash。

这是显示元数据和源码对照，没有重跑严格签名验证。显示命令的原 stdout 和执行时刻未单独保存；本记录在观察后按 Root 工具结果整理，明确保留这一来源限制，不冒充当时原始日志。[脱敏收据](../../../evidence/phase4/native/api-keychain-signature-continuity.json) SHA256 为 `4a691106c140cf242c6ef70844c42969dd03a50fe1f7e25cf84973bc5964b014`，同时绑定两份封存 artifact.json、私有观察摘要及既有源码说明。

新一次只读进程观察在 `2026-11-26T16:10:51.693Z` 完成，`ps` exit0，按旧公开导航诊断的已知项目可执行路径筛选，匹配 Native 进程0，未执行清理。它不枚举所有 WebKit、SecurityAgent 或系统弹窗，也不补造旧诊断退出时刻、退出码或退出原因。该诊断标识与模型密钥 service 不同，旧“找不到钥匙串”截图不能直接解释模型密钥授权等待。

Root 保存记录中未见两封存 App 的证书 pins 及所报告规范化显示要求差异；这不构成实际签名或访问控制因素已被排除。没有读取钥匙串项目、访问控制列表、可信应用或秘密，也不能排除 CDHash、路径、其他访问控制或系统交互因素。没有证明当前项目由哪份二进制创建、OS 已进入哪次调用、是否弹出提示或因何等待。`vault_call/timeout` 的界限仍以[build13 作者源码说明](build13-api-vault-timeout-source.md)为准。

没有新启动 App、模型、飞书、身份或 Codex 流程，没有修改钥匙串配置。当前安装14、最后实际 API 为13首回合失败，累计模型5/8、未知冻结57833保持；本轮本人钥匙串提示反馈仍未收到。后续真实凭据核对和模型复验应有独立、可审阅的具体范围，不以这份静态观察代替成功或授权。
