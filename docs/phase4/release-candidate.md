# Vesivo 1.0.0 / build27 自签名候选

本候选按本人 2026-12-01 调整的首发范围验收。整体独立复核与本地 develop→main 集成已完成；未公开上传、push、tag 或发布 Release。

最新最终分发复核见 [final-distribution-audit.md](final-distribution-audit.md)：自签名受控范围通过，普通用户默认信任发行仍有明确差距。该复核及测试收尾没有修改本候选字节。

| 项目 | 结果 |
|---|---|
| 分发 | Apple Silicon；自签名 DMG；手动覆盖升级 |
| 系统 | 最低 15.0 为声明；实际验证 macOS 27.2.1；15 实测按本人决定移出范围 |
| 签名 | Vesivo Code Signing；未经过 Apple 公证，不声称 Apple 信任 |
| 发行源码 | `8dccd94ce0bcc128fede25f6bbb960d2c0fc1b9f` |
| 发行源码树 | `ffc5e97f2538534055692a6c1d5cae7ebd45311e` |
| DMG SHA-256 | `61c9d6cbc0059981056221c6d5985d2cdf8853460f659a3d9f07045075f3922a` |
| Native SHA-256 | `a500fa07a468f3e6359b416e8ddd2ba6a3c6cd80fc0c297add05f0944b7aa250` |
| 资源 manifest SHA-256 | `fbaf3103e1e1ec3bc1dc900083f2820f83bef2b1641c7c55bb46d9dc09ef74b4` |
| 证书 SHA-256 | `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a` |

最终 DMG 和相同 `.app` 保留在总工作树 `.local/phase4-self-signed/candidate-28/`；DMG 名为 `Vesivo-1.0.0-build27-arm64-self-signed.dmg`。它们保持此前真实 API、Codex 与升级验收的同一字节，没有为本次补验重新签名或打包。此后的原生源码增量只有 test-only 检测注入可见性及回归测试，发行逻辑未改变；当前分支的测试与记录不能冒充已重新构建的另一个版本。

软件清理重装在真实 `/Applications/Vesivo.app` 和默认 `~/Library/Application Support/Vesivo` 完成。旧默认数据及旧安装包在项目私有 `.local/owner-adjusted-release-20261201/` 可恢复保留；新默认配置为空、全局暂停、代理关闭，应用已正常退出。真实模型验收使用的项目隔离数据、凭据和账本保留，未自动导入默认目录。恢复旧数据时先退出应用，按[使用与恢复](user/guide.md)操作；不要让旧程序直接打开已升级的数据库。

真实模型路径均使用同一签名 build27：API 为本人配置的服务及 `gpt-6-luna`，两轮加一次真实 `memory_search`；Codex 只读复用本人既有鉴权，独立配置／指令／运行目录，两轮加一次真实工具。代表性 0.3→27 的 33 表数据保持与旧版创建凭据的实际读取已通过。详细来源分别见[API](../../evidence/phase4/build27-api-tool-loop-result.json)、[Codex](../../evidence/phase4/build27-codex-tool-loop-result.json)及[升级](../../evidence/phase4/upgrade/build27-credential-upgrade-result.json)。

本轮软件清理重装及依赖模拟新增真实模型／飞书／Codex／钥匙串指令均为 0。累计模型 21/26、身份 46/48、飞书流程 25/28；已报 13,516、未知冻结 146,727，停止阈值占用 160,243/196,608。未知不作为实耗或费用，既有失败不退款，所有真实许可已撤销、任务取消、代理关闭。

保留的未测边界：物理睡眠／唤醒、菜单暂停双向切换、Root 对此前窗口实际隐藏的直接观察；新 macOS 用户／真实浏览器下载来源、新飞书用户应用开通、物理无 Codex 程序机器未另外实测。前述环境项按本人决定由软件清理重装、已有 CLI 连接及检测不可用模拟覆盖本轮目标。钥匙串反复提示的根因及跨重启授权持久性仍未证明，不承诺无提示升级。

完整用户说明、恢复办法和第三方许可证已随原候选封装。最终验收与独立复核索引见[总表](../../evidence/phase4/acceptance.json)；集成事实以实际本地 Git 和最终集成收据为准。公开发布仍由本人对具体渠道作决定。

待本人决定的公开分发方案：使用本仓库当前配置的 [Orivelle-Labs/Vesivo](https://github.com/Orivelle-Labs/Vesivo) GitHub 渠道，拟用版本标记 `v1.0.0`，上传上述同字节 DMG，并附 SHA-256、本页已知边界与用户说明；发布后重新下载核对封存摘要。这里只提出目标与动作，未查询或创建远端版本、上传产物或切换渠道；最终渠道、标记及发布时间由本人决定。
