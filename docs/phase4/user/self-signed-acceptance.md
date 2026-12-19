# 自签名范围、用户说明与验收门槛

2026-11-25，基线 `3b9d74b`，分支 `feature/vesivo-self-signed-ux`。本切片按主明确移交修改验收工具/测试/矩阵及既有用户说明。范围依据是 `adr-002-self-signed-distribution.md`、`self-signed-contract.md` 和已提交的 `config/release-scope.json`；没有执行签名、App启动、Keychain、真实飞书/模型或安装。

## 仅本次明确调整的三项

当前验收记录升级为 schema2，固定 `scopeId=phase4-self-signed-20261125`，scope逐项对应本人决定：

|旧项|当前记录|仍需实际完成|
|---|---|---|
|apple_signing|replaced → code_signing|固定真实自签名证书的主程序/Node/CLI签名及最小权限，拒ad-hoc/错pin|
|apple_notarization|replaced → distribution_artifact|真实自签名DMG、最终app/container字节及封存；不要求或伪造Apple Accepted/staple|
|macos15|removed_by_owner|本轮移除实际macOS15门槛，不记passed；最低15.0字段保留为声明|

其他15个当前必要项继续存在，包括签名后实际资源启动、干净安装/首次GUI连接、API独立模式、精确Codex路径、升级/凭据、实际较新系统、原生生命周期/sleep、非作者最终产物审查和main收口。`config/release-scope.json`不是任意skip接口；工具只接纳这一固定scope和这组精确变更，即使同时改矩阵和配置删除其他要求也拒绝。

原schema1/Developer ID规则保留为独立分支，仍要求Apple Accepted、app/DMG两份staple及macOS15。未修改的旧build1矩阵保存在 `evidence/phase4/ui/acceptance-developer-id-20261124.json`，测试用明确旧配置验证其断言。当前self-signed配置不能借schema1降级绕过pin或新门槛。

## 实际拥有收据与最终字节

新增来源类为 `code_signing: [real_code_signing]`、`distribution_artifact: [real_distribution_artifact]`，其余来源类保持。当前15个必要项均是not_run，旧passed与未签名工程证据仅保留历史来源，不自动转为build2真实签名运行通过。

除工程/静态说明两项之外，passed条目至少拥有一份项目内JSON收据，必要字段为：

```json
{
  "schemaVersion": 1,
  "phase": 4,
  "scopeId": "phase4-self-signed-20261125",
  "caseId": "实际案例ID",
  "status": "passed",
  "actual": true,
  "simulated": false,
  "sources": ["该案例的必要真实来源类别"],
  "nativeSha256": "最终主程序SHA256",
  "manifestSha256": "最终manifest SHA256",
  "dmgSha256": "最终DMG SHA256"
}
```

独立项还要求 `nonAuthor:true`、`blockingOpen:0`。主后续按实际6/7/8结果生成脱敏收据，附实际调用、用量和边界；该结构只是拥有来源/字节关联，不能制造真实执行。普通计划、仅改passed或填满来源字符串都不能替代它。完整gate另要求最终非作者审查完成并标明实际签名产物已审。

最终seal须为 `self_signed_sealed_acceptance_pending`，版本/build/架构/声明一致，signing四字段精确匹配 `config/release.json.signing` 的kind/subject/SHA256/SHA1。源码只保留公开pin，不要求仓库内DER证书文件；实际app/DMG中的嵌入证书仍由只读签名校验提取，核对两种摘要、身份、用途、有效期和签名，而不是仅相信seal JSON。notarization只记录 `performed:false`。DMG相对路径、最终字节SHA、app完整常规文件/执行位/目录清单以及schema4/protocol2/内嵌源提交/manifest signer均绑定。禁止self-signed app携带Apple票据 `Contents/CodeResources`，不豁免 `_CodeSignature` 以外任意文件。

gate在此基础上调用主的只读 `inspectApp` / `verifySignature` 再核主程序、嵌套代码及DMG真实固定签名；不启动应用，不签名、不访问私钥或提交Apple。资源签名静态通过仍不替代resources案例的实际signed_native启动收据。Gatekeeper评估/本人单应用批准与签名、Apple公证分开，不能要求Apple接受自签名，也不以删除隔离属性替代默认保护下的观察。

## 用户文案与必要检查

保留定稿颜色、CSS源、五导航、侧栏/顶栏及原交互。仅在关于/帮助中增加自签名、未Apple公证、预期公钥指纹和本人单应用批准说明；最低15是声明且尚未实测，版本/build继续从config显示。API仍由用户选择，没有把本轮实际验收地址或模型硬编码到产品。

指南依据 [Apple官方说明](https://support.apple.com/en-us/102445)描述系统提供的单应用批准；不要求全局Gatekeeper关闭、下载隔离删除或全局证书信任，组织限制不能绕过。官方直接open曾429，官方搜索缓存给出相同步骤；未操作任何系统设置。

- 验收定向13/13通过：旧scope三项、固定变更/降级/假passed与计划、真实拥有收据/摘要/非作者、错pin/ad-hoc/伪公证、app/DMG变动/额外目录/票据、无签名模拟包、祖先symlink及诊断不回显。
- Vue实际帮助模板2/2通过，验证build2和变更build/版本绑定、证书及未公证/未实测披露；没有用模板fixture冒充原生GUI。
- vue-tsc/Vite生产构建通过，使用既有项目内依赖，无安装。源CSS未改；本次生成CSS/JS有独立摘要，不借旧截图或旧产物字节。
- 当前矩阵bookkeeping通过，完整gate预期失败且complete=false：15项实际必要验收、最终审查及最终产物仍待完成。没有因scope变化直接标三项passed。

证据及源码/配置/构建输出摘要在 `evidence/phase4/ui/self-signed-scope.json`。这是作者的离线检查，不是非作者源码终审、真实自签名包验收或6/7/8完成。后续只由主串行安排实际操作，旧预算/unknown冻结/共享登录不动。

## 2026-11-25 签名材料位置增量

本人随后要求先按Orbit把签名材料放在 `~/Download`，主串行迁移原身份，指纹不变。按[材料位置契约](../signing-materials-location.md)，Git此前提交的是公开DER，不是私钥/P12/密码；本次决定由主从当前源码移除DER并保留原有公开pin，不重写历史。本分支只更新验收依赖，根config/DER删除由主在集成时落实。这里引用主的受控检查事实，本切片不读取或迁移真实材料，也不核验私钥内容。

验收工具只移除对源码DER路径的读取，fixture也不再复制源码证书。错pin/ad-hoc、无实际签名、最终字节/目录/真实拥有收据及旧DeveloperID分支保护均保留。用户的普通安装/公钥指纹核对不依赖签名材料的位置；UI与实际6/7/8状态未改。此前临时Keychain问题和相关实际操作保持暂停，不因本次位置调整继续执行。
