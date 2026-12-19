# 自签名资源协议原生切片

2026-11-25 后续调整：按本人新指令及 `cb3487b` 材料位置契约，原生已移除下述公开 DER 编译依赖，只保留编译内 `config.signing` 四字段精确 pin。此前 DER 核验与测试为原提交的历史截点；当前源码与最小复验见[材料迁移原生记录](download-materials-pin.md)。临时 Keychain 许可已暂停，没有开始真实签名或 6/7/8。

2026-11-25，A 在 `feature/vesivo-self-signed-native` / `.worktrees/vesivo-self-signed-native` 实施，基线 `3b9d74b`，代码提交 `b237ba5`。当前范围按 [ADR 006](../adr-002-self-signed-distribution.md)：本人选择专用真实自签名身份，Apple Developer ID/公证由明确新要求替代，macOS15实测已由本人移除，均不改记为通过。最低声明15.0保持；先前原生记录是其各自历史截点。

## 实现与必要验证

新增schema4/phase4、release.protocolVersion2；严格SelfSigned结构与历史DeveloperID结构互斥。新signer只接纳kind/subject/certificateSha256/certificateSha1四字段，逐值匹配编译内config.signing，并将公开DER编译进主程序核对其SHA256。空Team、混入旧签名字段、缺少/额外字段、错误证书、类型或协议混用全部拒绝。schema1/2/3原保护分支保留，不使用空Team兼容旧协议。

27资源/18源、全文件与祖先目录、执行位、原始来源锁、编译内manifest、磁盘精确副本、有界读取和逐组件无链接的目录FD校验共用原有保护。源锁继续指原始下载资产；签名后字节只进入最终files摘要。不豁免签名旁目录，不增加运行资源、不回退PATH。Tauri bundleVersion改2，版本1.0.0、bundleID、规范数据/Keychain服务、Codex边界和最小entitlements均未改。

实际执行项目内offline/locked定向Rust：9个发行用例通过（6个原保护组同时覆盖schema3和4、历史Developer ID元数据组、2个新身份/协议组），另2个原历史manifest用例通过，共11个唯一选择，失败/忽略0。新用例含证书SHA256/SHA1/subject/kind混用、unknown/缺字段、schema/protocol交叉降级；已有额外目录/文件、篡改、缺源、执行位、原锁、sidecar、symlink和超大替换断言全部保留。旧build漂移样本由2改1，是当前build2的反例，不删除或放宽原断言。

本轮未重复未变整套；当前Rust唯一用例库存92，不把该数量冒称本轮全套通过。项目内prepare再次验证原始固定资源27项。TMPDIR、CLANG module cache、CARGO_HOME/TARGET均指向本worktree，未安装依赖或接受Xcode许可。rustfmt和git diff检查通过。命令/源码/日志摘要见 [self-signed-engineering.json](../../../evidence/phase4/native/self-signed-engineering.json)。

## 证书CA:false的静态核对

只读取提交的公开DER，未读取加密私钥、p12或密码。该证书为RSA3072、subject/issuer均CN=Vesivo Code Signing，2026-11-25至2036-11-22，critical CA:false、critical digitalSignature、EKU仅codeSigning；SHA256为 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`。Node X509静态复核公钥自签名及指纹/用途/时效；私钥匹配检查由主负责，不作为A已读私钥的证明。

Apple官方 [SecPolicyCreateCodeSigning实现](https://github.com/apple-oss-distributions/Security/blob/main/OSX/sec/Security/SecPolicy.c#L2621) 对KU接受digitalSignature或nonRepudiation，并要求codeSigning EKU，没有在该叶策略加入CA:true要求。旧私有头注释说both，而实现明确either；不能据该旧注释扩大证书用途。官方[基础路径检查](https://github.com/apple-oss-distributions/Security/blob/main/trust/trustd/SecPolicyServer.c#L1130)将CA/keyCertSign检查放在签发路径的父证书边界；这不构成“代码签名叶必须CA:true”的证据。此为公开源码推断，未把其版本冒称本机macOS27.2.1二进制源码。

Apple [TN3161](https://developer.apple.com/documentation/technotes/tn3161-inside-code-signing-certificates)区分非Apple证书的签名与平台接受。结合当前公开证书，没有发现必须增加CA权限的确证，维持CA:false；实际identity选择、CMS签名和本机证书链行为须由主在明确临时Keychain许可后验证。静态X509成功、CA:false设计或固定指纹均不证明Gatekeeper默认接受。

## 未执行的真实操作

A本切片Keychain导入/读写、信任设置、代码签名、Apple提交、GUI启动、安装及真实模型/飞书/Codex调用均0。最终签名运行完整性、真实自签名DMG、首次连接/升级、6/7/8、生命周期和sleep/wake仍由主的批准环境/证据关闭；用户移除的macOS15实测不再作为本轮阻塞，也不标passed。
