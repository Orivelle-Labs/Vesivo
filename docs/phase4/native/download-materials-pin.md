# 材料改存 Download：原生 pin 调整

2026-11-25，A；基线 `cb3487b`，分支 `fix/vesivo-download-materials-native`。遵循[材料位置契约](../signing-materials-location.md)，只改原生加载器及本目录记录。实际材料迁移和 Orbit 只读观察由主串行负责；A 没有读取 `.local/self-signing` 或 Download 材料。

删除 `worker.rs` 对公开 DER 的 `include_bytes!` 和 DER SHA-256 重算。schema4/phase4/protocol2 仍要求 signer 精确四字段：`kind`、`subject`、`certificateSha256`、`certificateSha1`，逐值匹配编译内 `config/release.json.signing`，保持非空主体与摘要格式要求；没有读取旁边证书文件或磁盘配置的回退。既有身份、两个指纹均未更换。

实际 CMS/嵌入证书核验仍属于发行工具职责。此变更不改变工具核验要求，也不把固定 pin 当作已实际签名证明。schema1/2/3、原始来源锁与签名后摘要分离、27资源/18源、完整目录与执行位、编译内 manifest 锚点和磁盘精确副本、有界无链接读取全部保持原代码。Tauri build 2、版本1.0.0、最低15.0声明、bundle ID、Keychain归属及Codex边界未改。

最小复验为两个现有 Rust 用例，各 1/1 通过：四字段错配/缺失/未知字段与元数据拒绝；schema3/4、Developer ID/self-signed 的交叉协议拒绝及各自合法正例。仅移除旧用例的 DER 摘要断言，并改名为精确编译 pin；其全部负例保留。未改资源保护函数，未重复其已通过的完整性测试组或全套 92 项。项目内 offline/locked 环境、rustfmt 与 diff 检查通过，源码/日志摘要见[定向收据](../../../evidence/phase4/native/download-materials-pin.json)。

本轮没有读取私钥/P12/密码、没有访问 Keychain、签名、启动 App、网络或真实 6/7/8。此前临时 Keychain 许可问题暂停；本记录只交付原生依赖调整及离线证据，不声称材料迁移、签名或首发验收完成。C 将对固定提交作非作者审查。
