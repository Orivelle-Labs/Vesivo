# Download 材料引用与 pin-only gate 独立源审

2026-11-25，A 非作者只读审查：主 `5a54dc0` 及修复 `d96ef1a`，C gate `dba6142`。基线为材料位置契约 `cb3487b`；范围是工具、配置与公开文档/收据，不含实际材料。A 自己的原生变更 `6cfa468` 由 C 独立审查，不在本记录自审范围。

结论：没有未关闭阻塞。初审发现 `privateDownloadMaterialsPath` 使用 `os.homedir()`，其 POSIX 默认根可受继承的 HOME 影响，与“实际 owner Download”约束不符。主在 `d96ef1a` 改为操作系统提供的 `userInfo().homedir`；显式 `downloadRoot` 只保留给隔离 fixture，既有用例增加默认拒绝项目 fixture 根的断言。此项 A-DL-01 已关闭，没有修改 HOME 或通过真实 Download 访问来验证。

已核对主工具默认只接纳绝对路径、实际 owner 的真实 Download、单层 `Vesivo-Signing-*`、owner/700 目录，拒绝链接及 broken link；CLI 新建拒绝覆盖原身份。Node 材料读取仍先统一校验文件 owner/600、普通单链接和长度，再以无链接 FD 有界读取并核对前后元数据；导入 P12 前同样纳入预检查。临时 Keychain 入口先检查显式许可，Download 路径变化未移除其原有默认链/搜索列表与清理边界。当前许可按本人新指令暂停，代码中的许可选项不是新的执行授权。

`config.signing` 当前只含五个精确字段，其中四个公开 pin 返回给调用者；原主体和 SHA-256/SHA-1 未变。当前 Git 树已删 `publicCertificate` 和 DER 文件，历史保留。`verifySignature` 和 `inspectApp` 相对基线代码逐字未变：实际签名 requirement、嵌入叶证书两种摘要、主体/自签名/用途/有效期、entitlements 与最终资源/来源检查仍执行。移除的是仓库证书依赖，不是实际证书核验。

C `dba6142` 只移除 gate 中源码 DER 读取及 fixture 复制；seal/config 四字段精确一致、manifest4/protocol2、最终 DMG 摘要、App 完整文件/目录/执行位清单、实际 `inspectApp` 与 DMG `verifySignature`、真实拥有收据及旧 Developer ID 分支均保留。无签名的模拟包仍不能晋级。

检查了主 22/22 受影响日志与修复后既有 Download 用例 1/1 日志，后者是重叠复验，不相加成新增用例；C 的 7/7 取其固定公开作者收据。本审查不重复同状态检查。源码、函数及日志独立摘要见[固定收据](../../../evidence/phase4/native/independent-download-materials-tools.json)。

实际 11 份材料原样迁移、私钥/公钥匹配、权限与 Git 私有内容核对，只引用主的[公开执行记录](../signing-materials-location.md)。A 没有读取旧私钥目录或 Download，没有独立验证材料字节，没有 Keychain/sign/App/network/真实 6/7/8 操作。Orbit 的公开证书观察与原始不信任退出状态同样只是主记录，不据此将 Vesivo 签名、默认系统信任、安装或首发验收标为完成。
