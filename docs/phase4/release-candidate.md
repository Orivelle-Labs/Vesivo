# Vesivo 当前候选与验证范围

截至 2026-12-01，1.0.0 / build27 已按本人确认的受控自签名范围收口，尚未公开发布。当前范围以 [release-scope.json](../../config/release-scope.json)和[本人范围决定](../../evidence/phase4/owner-scope-20261201.json)为准；本文不扩大为默认 Apple 信任或所有环境均通过。

## 封存身份

| 项目             | 值                                                                 |
| ---------------- | ------------------------------------------------------------------ |
| 产物             | `Vesivo-1.0.0-build27-arm64-self-signed.dmg`                       |
| 分发             | Apple Silicon、自签名 DMG、手动覆盖升级                            |
| 最低系统         | 声明 15.0；实际验证 macOS 27.2.1                                   |
| 发行源码         | `8dccd94ce0bcc128fede25f6bbb960d2c0fc1b9f`                         |
| DMG SHA-256      | `61c9d6cbc0059981056221c6d5985d2cdf8853460f659a3d9f07045075f3922a` |
| Native SHA-256   | `a500fa07a468f3e6359b416e8ddd2ba6a3c6cd80fc0c297add05f0944b7aa250` |
| Manifest SHA-256 | `fbaf3103e1e1ec3bc1dc900083f2820f83bef2b1641c7c55bb46d9dc09ef74b4` |
| 证书 SHA-256     | `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a` |

原产物保留在主工作区的项目私有候选目录，路径由[验收总表](../../evidence/phase4/acceptance.json)与封存收据绑定。文档和测试收尾不等于重新构建、签名或验收了另一套发行字节。

## 已验证的关键能力

- 同一签名 build27 完成 [API](../../evidence/phase4/build27-api-tool-loop-result.json)及 [Codex](../../evidence/phase4/build27-codex-tool-loop-result.json)两轮模型和一次 `memory_search` 闭环，真实工具结果进入后续模型并被引用；不外推所有服务或版本。
- 代表性 0.3 数据的[直接升级](../../evidence/phase4/upgrade/build27-direct-data-upgrade.json)及[旧版凭据实际读取](../../evidence/phase4/upgrade/build27-credential-upgrade-result.json)通过，原账本、UUID、未知与冻结保留。
- 同 macOS 用户的软件[清理重装](../../evidence/phase4/build27-clean-reinstall-result.json)和空默认目录首次启动/重启通过；已有 CLI 连接按本人接受的等效范围复用。
- [Codex 不可用模拟](../../evidence/phase4/api-without-codex-simulation-result.json)覆盖检测入口、API 保存/恢复及本机 HTTP 工具续推，真实 SDK、钥匙串和模型服务调用为零。
- 原生单实例、关窗驻留、菜单恢复、暂停状态保持及正常退出按[本人接受的生命周期子集](../../evidence/phase4/native/build27-owner-accepted-lifecycle.json)判断。

2026-12-01 分发复核的 Node 结果为 740 通过、1 条需真实样本的签名篡改测试跳过；独立诊断工具另有 12 个合成目标。首轮过期 fixture 失败与修正复跑分开记录，不改生产保护或封存包。这些是当时结果，当前源码检查另见[验证指南](../testing/validation.md)。

## 仍需准确表达的范围

自签名已通过当前受控范围，Apple 公证未执行。macOS 15 实测、全新系统用户/新飞书用户、实际无 Codex 机器均不能由已有等效或模拟结果外推。物理睡眠唤醒、菜单暂停双向切换及此前窗口实际隐藏的直接观察未测；钥匙串反复提示根因与跨重启授权持久性未证明。

原验收已结束，任务与许可已撤销、代理关闭。146,727 未知冻结不算已证实实耗，剩余额度不构成新测试许可。未完成项按本人决定接受或暂缓，不在本次文档整理中新增真实测试或改写为通过。

公开发布需明确渠道、版本与操作范围，再对同一封存字节上传并下载核对。签名、产物身份、受控分发就绪和已经公开发布分别判断；当前没有公开 Release 的通过声明。安装、备份和恢复见[随包指南](user/guide.md)。
