# A 对发行脚本原生/签名边界的独立复核

2026-11-24。A 非作者先审主固定 `bb683d9` 的 `tools/phase4/integrity.mjs`、`release.mjs`、`acceptance.mjs`，发现一项首发阻塞；随后只复核修复 `5eab003` 与新增必要用例。此审查不执行真实签名、Keychain、公证、安装或 GUI。

## 发现及关闭

**A4-R01，P1，已关闭。** 原 app 精确清单只接纳 `Contents/_CodeSignature/CodeResources`，装订后仍与未装订的全树比较。Apple stapler 另写 `Contents/CodeResources`，会使真实 Accepted 后的合法装订必然被拒绝；DMG 若原位装订后中断，其原提交摘要也不能用于恢复。路径依据包括已读本机 Apple CLT `usr/share/man/man1/stapler.1` 关于 `Contents/CodeResources` 的说明，和官方[自定义公证流程](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)关于先签名、公证、后装订的顺序。

`5eab003` 保留签名原 app 与提交 ZIP/DMG 原件；每次明确恢复从同一已 Accepted 原件复制到新的项目装订目录，中断副本保留。成功 staple/validate 后，app 只准新增一个普通、非执行的精确票据文件，其他文件逐项不变，并保存票据 SHA 和独立装订全树。DMG 对副本装订后立即记录新摘要，封存前后复核；容器内 app 票据也再次 validate。没有忽略整个目录、重新签内层代码或覆盖旧摘要。

复核同时确认状态写入用唯一 pending 文件加原子 rename，日志文件带唯一标识；中断不会因复用 pending/日志名而覆盖首失败。主补齐的全构建来源冻结和装订后 DMG 冻结也有直接反例用例，另由B负责该范围的交叉复核。

## 其余有界结论

来源链先验证原始 archive/binary，再按不同最小 entitlement 签 Node/CLI，生成最终资源 manifest并编入主程序，Tauri以 `--no-sign` 构建，最后仅签外层app。无 `--deep` 签名、任意 PATH/Codex 复制或全局Keychain配置写入。Developer ID/Team/证书摘要、Hardened Runtime、安全时间戳和实际 entitlement 集合分项验证；公证要同时绑定 Accepted、submission ID、payload SHA 和无issue日志，上传回执不算成功。最终收据清楚保留 native acceptance pending，不能单靠脚本变成已可分发。

A 在固定脚本仍与 `5eab003` 一致时独立重跑3个受影响合成例，3/3通过，失败/取消/跳过0：完整源码输入漂移/未跟踪文件拒绝、app只新增精确票据并冻结原字节、装订后容器修改/链接替换拒绝。日志和摘要见 [engineering.json](../../../evidence/phase4/native/engineering.json) 的 `independentReleaseReview`。

该原生/签名源码切片当前未关闭阻塞0。许可证生成切片、总集成构建、最终 Developer ID/Apple 服务、真实用户/系统/凭据及安装验收仍由各自必要证据关闭；合成票据数组不冒称真实票据、真实 stapler 运行或正式分发成功。
