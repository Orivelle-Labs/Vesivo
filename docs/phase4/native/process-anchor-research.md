# 清理临时 Keychain 后的进程内锚点研究

后续已排除该诊断方向：主在正常 macOS 工具权限下，用未放宽的原验证器核对同一清理后探针，完整通过；此前失败来自工具沙盒无法连接系统 trust 服务。下文只保留历史研究，不再建议接线。A 已停止未完成实现，未将新 C 工具加入 Git，原字节和首失败保留；见[停止收据](../../../evidence/phase4/native/pinned-verifier-stopped.json)。

2026-11-25，A。仅研究本机 macOS SDK 27.2 公开头文件、Apple 官方文档/开源代码及主允许的公开 signer-probe；未实现产品或更改 gate/签名 flags。

主报告：原探针在临时链存在时签名、验证、执行通过，清理确认成功；清理后的同一验证出现 `Code signature validation failed` 与 `Embedded certificate missing`。A 只读核对公开 probe 的 arm64 Mach-O/签名 blob 和原收据，不把原收据当成清理后验证通过。探针 SHA-256 为 `0f3080120bc91a657f05d9d22aa3a4e308bfb3b41f2d9cedfe191fee7213669a`。

## 已确定的 API 边界

- Apple [Configuring a Trust](https://developer.apple.com/documentation/security/configuring-a-trust) 允许给**新建的单个 SecTrust** 指定 anchor；其他验证与系统信任不受影响。配合 `SecTrustSetAnchorCertificatesOnly(true)` 和禁网络，不添加全局信任或 Keychain。
- [kSecCodeInfoTrust](https://developer.apple.com/documentation/security/kseccodeinfotrust) 是共享活动对象；修改它的行为未定义，不能将其当作给 SecStaticCode 注入 anchor 的接口。本机公开 SecStaticCode API 未提供自定义 anchor 参数。
- [SecStaticCodeSetValidationConditions](https://github.com/apple-oss-distributions/Security/blob/main/OSX/libsecurity_codesigning/lib/SecStaticCodePriv.h#L64) 是 private/checkfix SPI，源码条件为 errors/omissions；不采用。
- 普通 `NOT_TRUSTED` 会在目录验证阶段中断，不能证明后续页和资源已检查。Apple [完整验证入口](https://github.com/apple-oss-distributions/Security/blob/main/OSX/libsecurity_codesigning/lib/SecStaticCode.cpp#L131) 的 embedded-policy 分支则在 `staticValidate` 之后才返回特定的 `errSecCSSignatureUntrusted`（-66996）。本机公开 CSCommon.h 暴露该策略枚举，但公开源码不是当前 macOS 二进制的证明。

## 最小待验证组合方案

这是需要诊断实证的候选，不是已获准替换 gate 的实现：

1. 为不变的目标新建 SecStaticCode，先调用完整 `SecStaticCodeCheckValidityWithErrors`，使用 all-architectures、strict、nested-code、no-network 与 embedded-policy，附 identifier/leaf pin requirement；绝不设置 DoNotValidateExecutable、DoNotValidateResources 或 BasicValidateOnly。仅将成功或特定 -66996 作为进入下一层的条件，其他错误立即拒绝。不要先用普通验证污染同一对象的缓存。
2. 从同一对象的 `kSecCodeInfoCMS` 取得非空原 CMS。用公开 [CMSDecoderCopySignerCert](https://developer.apple.com/documentation/security/cmsdecodercopysignercert(_:_:_:)) 路线：Finalize 后 `CMSDecoderGetNumSigners == 1`，取得实际 signer leaf。只解码不是签名通过；完整 CMS/CodeDirectory/页/特殊槽/资源验证仍由上一步承担。
3. 对该实际 leaf 检查两种固定指纹、主体、自签名、CA:false、唯一 codeSigning EKU 与当前时效。使用公开 `SecPolicyCreateWithProperties(kSecPolicyAppleCodeSigning,NULL)` 新建独立 SecTrust，anchor 仅该 leaf，anchors-only、禁网络，要求 `SecTrustEvaluateWithError` 真正成功。不要使用未在公开头中声明的 SecPolicyCreateCodeSigning，也不设置 exceptions 或允许过期。
4. 两层同时成立才有候选的“固定发布者密码学/完整性”结果；同时继续精确 App/27资源/18源/目录/执行位/manifest/最终 DMG 摘要与 entitlements 核验。记录普通系统信任失败和 Gatekeeper 观察，不改写成系统默认接受。多架构不得只核一份 signer；当前 arm64 首发可先严格拒绝非单一支持格式。

[公开静态验证文档](https://developer.apple.com/documentation/security/secstaticcodecheckvaliditywitherrors(_:_:_:_:)) 要求代码在检查中及检查后不被修改。诊断应使用项目内冻结副本，检查前后摘要/清单相同；每次建立新 API 对象。SDK 只表明接口存在，不能替代当前宿主行为验证。

## 采用前最少实证与停止点

先只读验证清理后的旧公开探针，再对项目内副本分别破坏代码页、CMS、requirement/entitlements，确认都拒绝；验证缺 CMS/ad-hoc、错误 pin 和无独立 trust 成功绝不晋级。仅 standalone 探针无法证明资源路径：还需有实际签名且封有 CodeResources 的受控 bundle 正例与资源篡改/额外项负例，以及 DMG 格式正反例，再独立审查工具和 gate 接线。旧探针不得重签或重写。

若本机该策略未产生预期的完整校验后结果，或任一篡改例未拒绝，就保留失败、停用候选路线，不吞普通 NOT_TRUSTED、不改全局信任、不改用私有容错 SPI，也不提前实现完整 Mach-O/资源解析器来绕开问题。现有 gate 继续失败；新方案必须有独立实证才可启用。

A 本次无编译/行为验证、无签名/Keychain/信任变更、无 App/探针执行、无私钥或 Downloads 材料读取。研究来源、SDK 和公开探针摘要见[研究收据](../../../evidence/phase4/native/process-anchor-research.json)。
