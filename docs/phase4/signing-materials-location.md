# 签名材料改存 Download

**2026-11-25最新纠正：** 本人表示目录应为 `~/Downloads`，已自行迁移，并允许继续推进。当前唯一操作引用为 `~/Downloads/Vesivo-Signing-20261125`；原下文Download为之前的历史截点。主核对旧位置不存在，新目录700、五个必要文件600，原公私钥匹配且两种指纹均未变。工具默认根同步改为操作系统提供的本人Downloads，继续按已审阅范围先运行签名探针，通过后再构建候选；临时Keychain仅按原方案创建及清理，不增加系统信任或真实服务范围。

同日执行环境纠正：受限工具沙盒内的标准验签/CMS提取错误不能单独判断macOS实际信任状态。在正常macOS工具权限下，已清理临时Keychain的Vesivo原probe通过完全未改的原严格验签。原失败记录保留并按环境解释，新的替代验证器方向已停止，未改系统信任或减弱判定。后续签名与独立验收使用正常macOS工具权限访问系统信任服务。

2026-11-25，本人新指令优先：先按 Orbit 在 `~/Download` 准备材料，并只读参考本机安装版。此前项目内临时 Keychain 的许可问题暂停，不作为实际签名授权。

当前 Git 曾提交的只有公开 DER 证书，不含私钥、P12 或密码；这些私有文件位于忽略的 `.local`，未 push。本次从当前源码移除公开 DER，改为和 Orbit 一样只固定公开指纹及身份元数据，不重写既有历史。

保留已生成的 Vesivo 专用身份，不生成第二套密钥或更换指纹。将原材料目录完整迁到 `~/Download/Vesivo-Signing-20261125`，目录700/文件600，拒绝覆盖、链接或不安全权限；迁移后核对原材料字节、私钥公钥匹配和固定指纹，保留原诊断。生成本地指纹文件与使用说明，不上传材料，不导入Keychain、不改变信任或默认配置。

## 本轮最少完成条件

1. 核对私钥/P12/密码在当前Git及对象库中无对应内容，并记录公开DER提交事实。
2. 只读提取本机Orbit的公开签名信息，按实际退出状态记录，不把已安装等同默认信任验收通过。
3. Download中只有一套原身份材料，来源/权限/摘要核对通过；当前源码仅保留公开pin，实际签名仍校验嵌入证书、身份、权限与字节。
4. 仅补受影响的原生pin、工具及gate测试，交叉审查后显式合入develop；不触发原签名许可或第6/7/8的真实调用。

## 所有权

|角色|本轮文件|
|---|---|
|主|根config、tools/phase4/{integrity,self-signed-identity,self-signed-keychain,self-signed-release}.mjs及其测试，材料迁移和Orbit只读观察；本文件/根证据/集成|
|A|src-tauri/原生编译pin改为仅公开指纹；对应定向测试、native文档/证据；非作者复核主|
|C|tools/phase4/acceptance.mjs、其测试、用户指南/帮助中的材料或公钥文件引用；保留真实嵌入证书核验和旧规则；非作者复核A|

从本契约固定提交开展，复用各自独立worktree并新建fix分支；不改Orbit，不访问私有材料或真实账户，不并行签改产物。主串行操作Download材料。第6/7/8、干净用户及其他原目标继续保留，当前调整只处理材料位置与Git内容。

## 实际材料与Git核对

材料已原样迁到 `~/Download/Vesivo-Signing-20261125`，11个原文件的字节/摘要全部一致，目录700、文件600；新增仅为本地指纹、清单和README。原项目私有目录已不存在，没有另造一套密钥，证书SHA256仍为 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`。加密私钥与公钥匹配、用途和有效期核对通过。材料目录及清单不进入Git。

迁移前只读计算加密私钥、P12和两份密码文件各自Git blob标识（不写入对象库），核对对应内容在Git对象库均不存在，私有目录在所有本地引用中无跟踪路径历史；未打印内容或其摘要。公开DER曾于 `3b9d74b` 提交，不能说“从未提交过证书”。本次只从当前源码移除该公开文件，历史保留，无push或历史重写。

## 本机Orbit只读观察

`/Applications/Orivelle Orbit.app` 为1.0.11、arm64、bundle ID `io.orivelle.orbit`，启用Hardened Runtime、无Team ID。其CMS含一张自签名EC代码签名证书，subject/issuer为Morton Li、CA:false、EKU仅codeSigning；SHA256 `feee897c91f36cafe6ae34cd4ad50f701c89d688df68dd22d09e0ffd77635feb` 与Orbit仓库固定值一致。参考的是“源码只保留公开pin、材料独立保管、真实证书签名”，不复制Orbit身份或私钥。

本机标准 `codesign --verify --deep --strict` 加标识/叶pin的两次核验均退出1，原诊断 `CSSMERR_TP_NOT_TRUSTED`；普通证书提取退出0但未写证书文件，不能冒称验证通过。按 [Apple TN3161](https://developer.apple.com/documentation/technotes/tn3161-inside-code-signing-certificates) 的只读 `--dump-cms` 流程提取CMS后可核对实际公开证书。Apple说明普通display/extract会重新建立信任链，不保证直接列出CMS内证书，二者观察应分开记录。保留首失败日志与后续观察，没有修改Orbit、导入其证书、调整信任或启动其服务。

这项参考不替代Vesivo最终签名/运行/安装实证，也未改变严格gate去接受不可信或缺证书的包。后续签名探针若遇到同类问题须保留实际结果并重新审阅方案；当前只完成材料位置与Git内容调整。
