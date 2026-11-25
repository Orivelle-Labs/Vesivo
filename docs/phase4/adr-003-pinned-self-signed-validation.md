# ADR 007 — 清理Keychain后的自签名完整验证

**状态：已排除、未接线。** 同日主在正常macOS工具权限下，用完全未改的原 `verifySignature` 对已清理临时Keychain的同一probe复核，所有检查通过、errors为空，Keychain/信任修改0。此前普通strict/CMS提取失败及后续SecTrust内部错误来自受限工具沙盒访问系统信任服务的环境，不能归因为已清理Keychain或签名产物。保持原严格codesign、实际证书提取、pin/用途/时效/Runtime/entitlements及文件校验；删除未接线的wrapper，不合入新C helper或替代判定。下面仅保留诊断过程的历史截点，不再是建议执行方案。候选另补清理后在正常权限下使用原验证器复核，失败即停。

2026-11-25，实施中，未据此宣布签名验收通过。用户纠正为Downloads并允许按此前具体范围继续。`signer-probe-01` 使用原专用身份，在临时Keychain存在时签名、检查和执行通过，随后默认/搜索项保持且自身链清理确认。清理后同一文件的普通严格检查失败、普通证书提取不产出文件；CMS实际仍含同一固定证书。这与本机Orbit的观察一致，不能借签名环境中的成功冒充清理后的独立核验。

## 必须同时成立的检查

仅self-signed分支增加固定版本验证器，Developer ID旧分支保持原严格规则。使用公开Security/CoreFoundation/CMS API，完全不修改全局信任、Keychain或候选字节：

1. 对fresh SecStaticCode先运行all-architectures、strict、no-network、consider-expiration和公开embedded-policy的完整静态检查。没有DoNotValidateExecutable/Resources、basic-only、quick-check或private omissions/errors。只能进入成功或明确的末尾 `errSecCSSignatureUntrusted(-66996)` 分支；普通 `CSSMERR_TP_NOT_TRUSTED` 仍失败。Apple公开实现将该特定状态置于完整staticValidate之后；源码推断仍须本机反例实证。
2. 从该对象实际CMS取得唯一signer和唯一leaf，核对SHA256及SHA1为编译/源码固定公开pin。对这张已pin证书创建全新独立SecTrust(CodeSigning)，唯一显式anchor、anchorsOnly、禁网络；必须实际信任求值成功。不得修改共享 `kSecCodeInfoTrust`。
3. 原有Node X509的主体、自签名、CA:false、精确codeSigning用途和当前有效期、Runtime、标识和最小entitlements检查继续执行；原资源/源锁/目录/文件/最终容器检查不变。静态层终点或证书层单独均不足以通过。
4. 普通系统信任结果另记，明确此方案不代表Apple公证或Gatekeeper默认接受。

初始只读C诊断在清理后的旧probe上：普通完整策略返回原trust错误，embedded完整策略返回-66996。它尚未包含独立anchor求值或资源负例，不是新验证器成功证据。既有失败与诊断保留 `.local/phase4-self-signed/signer-probe-01/` 和 `.local/verification-api-probe/`。

## 接线前最少实证

需对同一固定身份的真实签名本机fixture，先退出/清理临时链，再验证正确MachO、真实App资源及DMG；对应代码页/CMS/Info.plist/资源/容器变更、错标识/错pin、unsigned/ad-hoc均拒绝。仅修改项目内副本，不执行受损文件，不借伪收据或忽略原字段凑成功。fixture签名仍由主在已审临时Keychain边界内串行完成，无模型/飞书/安装/Apple提交。检查失败即保留，不接线或发布。

## 公共契约与所有权

|角色|本次独占工作|
|---|---|
|主|tools/phase4/self-signed-verifier.mjs、integrity/release接线、签名fixture/实际候选、根证据与集成|
|A|明确移交 tools/phase4/verify-self-signed.c、native研究/收据；公开API完整静态+唯一CMS leaf+独立anchor；非作者复核主wrapper|
|C|明确移交 test/phase4/release/self-signed-verifier.test.mjs；项目内副本篡改负例、独立复核A/CMS和最终产物；不签名或访问材料|

C helper参数依次为目标path、identifier、SHA256、SHA1、证书输出path。success JSON字段固定：ok、policy=`pinned-self-signed-full-static-v1`、staticStatus、anchorTrusted、signerCount、certificateCount、certificateSha256、certificateSha1、flags；public DER仅写到主提供的新项目私有目录，O_EXCL/O_NOFOLLOW/600，不写Git。错误必须退出非0，无私钥或目标正文输出。

wrapper仅用现有Apple clang/framework，在项目私有目录编译验证工具并记录/核对其字节，不全局安装依赖；不运行被检查的目标App。当前仅移交上述单C文件和单测试文件，其他所有权不变。

依据：[Apple SecStaticCode公开实现](https://github.com/apple-oss-distributions/Security/blob/main/OSX/libsecurity_codesigning/lib/SecStaticCode.cpp)、[共享trust对象约束](https://developer.apple.com/documentation/security/kseccodeinfotrust)、本机公开SDK头及 [A研究收据](native/process-anchor-research.md)。
