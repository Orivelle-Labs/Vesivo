# 实际自签名候选的原严格链副本验收计划

## 当前结果：candidate-01 独立静态核验通过

2026-11-25，C 在本机 Apple Silicon/macOS 27.2.1，以正常 macOS 工具权限 (`require_escalated`) 一次执行下述 13 个行为用例：3 个原件正例成功，10 个变体/错误身份均拒绝，0 失败/跳过。Node 汇总为 14/14，包含 1 个外层测试容器；不是另一次完整业务回归。App 正例的 Node、CLI、主程序 3 项真实签名均通过。代码页、CMS、合法 Info.plist、已封存资源及 DMG 改动均实际触发原 helper 的 `Code signature validation failed`，并非只由附带清单或语法错误拒绝。

对应来源为冻结提交 `3fa33828f3efb61310f70201c153e1253a5c94e5`、树 `d6774ab414a235a0c60d5bc264acbdac49fcae17`。原 `integrity.mjs` 摘要为 `8854b95d116bcce7cc87b2846ecf98a86f0b0210378f7cdc4c98ea2e8a96d6b2`；与测试实际导入源码相同。C 非作者确认完整 `verifySignature`/`inspectApp` 函数与原基线逐字一致，没有新验证器、trust 例外或新增接线。C 所写测试本身仍交主/A非作者审阅。

|封存对象|SHA-256|
|---|---|
|原生主程序|`f32f83ead113cb1d8f6cfecee327b4599a517e78fa1b3e855fcc8eb391573ed9`|
|build manifest|`75c4062fa8c1745afb4693fdc39fe24e226f73b5c5bcea6db1a8d4556e7de9b4`|
|最终 DMG|`6e7851fce76b45fe994a02c80667d043b8c24a335f4e46e10f9b7e36d7238d64`|

原件 App 的 34 文件/16 目录、DMG、公开收据及 unsigned/ad-hoc 样本在检查前后均保持不变。仅在明确批准的项目副本上改变字节；未启动目标、签名、操作 Keychain/信任、挂载、安装或发起模型/飞书调用。主已拥有的临时链清理收据被核对，C 没有重新操作该链。

准备阶段曾发现测试定位器只支持 DER，而实际 Apple CMS 使用 BER 不定长。首个定位断言及修复结果原样保留在项目 `.local`；只改测试定位器，在原签名 helper 调用 0 次、目标执行 0 次、字节修改 0 次时解决。之后首次实际 13 例全部通过，没有重跑或把解析器限制当产物失败。

公开三摘要绑定记录见 [独立静态收据](../../../evidence/phase4/ui/self-signed-artifact-static-candidate-01.json)。这只证明对应字节的独立静态来源、真实签名和篡改拒绝；不是 GUI/资源运行、首次安装、真实模型/飞书/Keychain、升级、睡眠、生命周期或 macOS 15 实测，也没有改总矩阵、宣称阶段完成或公开发布。

## 原始计划（执行前截点）

2026-11-25，C 从冻结源码 `3fa33828f3efb61310f70201c153e1253a5c94e5` 建立独立 `fix/vesivo-self-signed-artifact-tests` 分支。主正在构建 candidate-01，尚无成功 artifact；本记录只准备计划，不填写验收通过。测试文件独占路径为 `test/phase4/release/self-signed-artifact.test.mjs`。

使用现有 `tools/phase4/integrity.mjs` 的 `verifySignature`、`inspectApp`、清单及 plist helpers，不引入新验证器或改变 API。相对 `cb3487b`，完整 `verifySignature`/`inspectApp` 函数字节未变；此前公开 DER 依赖调整只作用于配置 pin 读取及相应诊断文案。self-signed 仍表示固定真实证书签名，不表示 ad-hoc、Apple 公证或默认 Gatekeeper 接受。原 Developer ID 检查不变。

先取得主封存的 artifact、build manifest、App/DMG 的明确路径及已有 unsigned/ad-hoc 样本。要求 artifact 确认临时链清理，并记录清理后使用原严格策略实际复核成功；核对 source commit/tree、四字段签名 pin、manifest/最终 DMG 摘要和完整 App 文件/目录清单。C 只复制这些明确无密钥的文件到项目 `.local` 新目录，先核复制字节一致；不递归读取签名运行目录或 Downloads 材料。unsigned/ad-hoc 样本由主提供既有样本，C 不执行签名命令。

所有实际验签通过 `exec_command` 的正常 macOS 工具权限运行，使用系统 `codesign`、`plutil`、`otool` 和现有 helper。工具沙盒无法连接系统 trust 服务的错误单独记为环境问题，不能当产物签名判断，也不能以忽略错误来通过。只静态读取原件，修改项目副本；不启动 App、Mach-O、Node、CLI 或受损目标，不安装、挂载、改 Keychain/信任/隔离属性或发起模型/飞书调用。

|用例|最少检查及明确结果|
|---|---|
|原 App 正例|`inspectApp` 默认要求签名；固定 manifest/source/supplements，准确 App 清单、原生及两项嵌套代码全部通过|
|原 Mach-O 正例|单独对原生主程序使用正确 pin/identifier、Runtime 和空 entitlements 运行 `verifySignature`|
|原 DMG 正例|封存摘要一致，使用正确 pin/DMG identifier、`runtime:false`、空 entitlements 运行 `verifySignature`|
|代码页变化|只翻转主程序 `__TEXT.__text` 一字节，保留原签名 blob；原严格 helper 拒绝|
|CMS 变化|只翻转实际 CMS signerInfo 的 signature OCTET 一字节，保留证书/CodeDirectory/ASN.1 结构；原严格 helper 拒绝|
|Info.plist 变化|App 副本增加不影响既有策略值的普通键，`plutil` 仍确认合法；必须由主程序严格签名拒绝，不能只靠 plist 语法错误|
|资源变化|只改已封存普通资源一字节，CodeResources 不变；App 严格签名与对应资源/补文摘要均拒绝|
|DMG 变化|只改 UDIF data fork 一字节，保留签名结构；原严格 helper 拒绝|
|错误 identifier|原始签名字节及双 pin 不变，单独错误 identifier 必须拒绝|
|错误 SHA256 / SHA1|原始签名字节及正确 identifier 不变，分别只改一个 pin，两个用例均拒绝|
|unsigned / ad-hoc|真实无证书样本分别拒绝；不把 linker ad-hoc 当固定真实证书|

计划共 3 个实际正例、10 个拒绝例，App 正例包含 3 项签名子检查。每个破坏例先确认副本与原件一致，修改后确认只变预期路径/区间。全部检查后重新核原件 App 清单与 DMG 摘要。任何首失败保留，不覆盖或用重试掩盖。

执行收据将记录正常权限环境、helper 源摘要、封存三摘要（native/manifest/DMG）、各变体前后摘要/范围、实际 helper 返回及原件未变。结果只证明对应最终字节的独立静态来源/签名/篡改检查，不证明干净首次安装、真实运行、Keychain访问、API/Codex、飞书、升级、睡眠或生命周期；不自行改总验收矩阵。C 作者测试仍需主/A非作者审阅。
