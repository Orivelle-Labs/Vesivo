# B 独立审 A 自签名原生切片

2026-11-25，非作者 B 只读 `.worktrees/vesivo-self-signed-native` 固定 `3f841f8`，产品源码为 `b237ba5`，共同基线 `3b9d74b`。审阅完整忽略纯空格差异及新增文档/收据，未修改 A 工作树。结论：本范围 **0 实质阻塞**，可集成；不是最终签名包验收。

核对 `src-tauri/src/worker.rs` 的 schema4 / protocol2 精确结构：untagged enum 的两种 release 类型都拒绝未知字段，schema3/DeveloperID 与 schema4/self-signed 只能在各自分支接受。四个 signer 字段逐值匹配编译 config；SHA256 又绑定编译公开 DER；未知、混入旧 Team/SHA1 字段、缺字段、错指纹及交叉降级有负例。新 schema 进入同一套完整 27 资源/18 源、目录/执行位、来源锁、编译 manifest 精确副本、有界逐组件无链接读取保护；未见 PATH / 源树回退或跳过摘要。schema1/2/3 历史分支仍保留。

Tauri 唯一配置变化为 bundleVersion 1→2；版本 1.0.0、标识 `app.vesivo.client`、最低声明 15.0、entitlements、规范数据目录/Keychain 算法及 Codex 隔离未改。本轮未重复业务/迁移或历史全套。

独立读取提交的公开 DER 并以 Node X509/crypto 计算：SHA256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`、SHA1 `1792602f2178cc07189c060407dca3cfde703e79`，与 config 一致；subject/issuer 均 `CN=Vesivo Code Signing`，RSA3072，CA:false，仅 codeSigning EKU，自签名可由该公钥验证。仅解析公钥，不读取加密私钥/PKCS12/密码，不评估系统信任。没有把 Apple 上游源码推断当成本机证书策略实测；本审不追加“CA:false 必被 macOS 接受”的结论。

独立重算 A 两个源码和 9 项 distribution / 2 项历史 manifest 测试日志 SHA256，均匹配作者收据；日志实际各为通过 9/2、失败/忽略 0，完整库存 92 没有被冒充本轮全套。独立源审足以检查本次协议分支，未重复这些同字节离线测试。作者文档清楚保留独立审查 pending 与全部真实操作 0，Developer ID/公证替换、macOS15实测 removed_by_owner 均未记 passed。

详细摘要见 [独立审查收据](../../../evidence/phase4/backend/independent-self-signed-native.json)。B 本审 Keychain、签名、信任设置、Apple 提交、GUI、模型/飞书/Codex 全部 0；最终 CMS、实际证书选择、运行校验、自签名 DMG、正常系统批准及真实 6/7/8 仍待主独立直接证据。
