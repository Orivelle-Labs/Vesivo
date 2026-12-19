# Vesivo 1.0.0 build27 分发验收记录

**历史产物，未公开发布。** 2026-12-01 的[范围决定](../../evidence/phase4/owner-scope-20261201.json)和[验收总表](../../evidence/phase4/acceptance.json)记录了这份自签名 DMG 的实测、复用及模拟结果。下列摘要仅供核对这份旧包。当前青雀的用法见[使用指南](user/guide.md)，新构建的版本与校验方式见[开发与发布](../development/build-and-release.md)。

## 封存身份

| 项目 | 记录值 |
| --- | --- |
| 产物 | `Vesivo-1.0.0-build27-arm64-self-signed.dmg` |
| 分发 | Apple 芯片 Mac、自签名 DMG、手动覆盖升级 |
| 系统 | 声明最低 15.0，实测 macOS 27.2.1 |
| 发行源码 | `8dccd94ce0bcc128fede25f6bbb960d2c0fc1b9f` |
| DMG SHA-256 | `61c9d6cbc0059981056221c6d5985d2cdf8853460f659a3d9f07045075f3922a` |
| 原生程序 SHA-256 | `a500fa07a468f3e6359b416e8ddd2ba6a3c6cd80fc0c297add05f0944b7aa250` |
| 资源清单 SHA-256 | `fbaf3103e1e1ec3bc1dc900083f2820f83bef2b1641c7c55bb46d9dc09ef74b4` |
| 证书 SHA-256 | `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a` |

## 验证方法与结果

| 项目 | 证据与结论 |
| --- | --- |
| 签名 | 主应用、Node、CLI 和 DMG 使用同一固定证书核验。按[分发决策](adr-002-self-signed-distribution.md)采用自签名，未做 Apple 公证。 |
| 真实模型 | 同一签名包分别完成 [API](../../evidence/phase4/build27-api-tool-loop-result.json) 和[当时的 Codex](../../evidence/phase4/build27-codex-tool-loop-result.json)各两轮推理、一次 `memory_search`。工具结果进入第二轮输入且被引用。这些记录不验证现行 ChatGPT 登录。 |
| 升级 | 代表性 0.3 数据[直接升级](../../evidence/phase4/upgrade/build27-direct-data-upgrade.json)及[旧凭据读取](../../evidence/phase4/upgrade/build27-credential-upgrade-result.json)通过，原账本、UUID 和未知预留保留。 |
| 重装与连接 | [同用户清理重装](../../evidence/phase4/build27-clean-reinstall-result.json)覆盖空默认目录的首次启动和重启。连接采用同一用户恢复既有配置的结果。未测试新 macOS 用户、新飞书用户或新组织首次开通。 |
| 依赖缺失 | [Codex 不可用模拟](../../evidence/phase4/api-without-codex-simulation-result.json)覆盖检测、API 保存与恢复、本机 HTTP 工具续推。未使用真实 SDK、钥匙串或模型服务，未测试实际未安装该程序的机器。 |
| 原生生命周期 | [生命周期记录](../../evidence/phase4/native/build27-owner-accepted-lifecycle.json)包含 build27 的单实例、驻留与退出，以及 build23 的本人菜单恢复和暂停状态保持。复用了经检查未变化的实现。 |

当时的 Node 复核通过 740 项，1 项需要真实样本的签名篡改检查跳过。独立诊断工具另有 12 个合成检查。过期测试样本造成的首次失败和修正后的复跑分别记录，封存包保持原字节。

## 未测范围与结束状态

macOS 15、物理睡眠唤醒、菜单暂停双向切换及此前窗口实际隐藏的直接观察未完成。钥匙串反复提示的根因及跨重启授权持久性仍未证明。原生运行、签名有效和公开渠道下载安装各有独立的验证范围。

当次任务已取消、许可已撤销、代理已关闭。历史未知预留合计 146,727，不能计作已证实消耗。原回执不授予后续操作权限。当前检出版本与历史报告不匹配时，按[四期版本核对](../testing/validation.md#四期版本核对)解释检查结果。
