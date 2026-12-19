# ADR 006 — 按本人新决定采用自签名候选

2026-11-25采用，基线develop `f320cc9fd52daa2d1cb8e4f9064a5cdf0643307a`。本人明确“参考Orbit，使用自签名证书；随后推进6、7、8；砍掉9”，并选择新建Vesivo专用证书，私钥留项目内。当前工作不继承已关闭的模型/飞书预算。

同日后续决定优先：本人改为先在 `~/Download` 准备材料。原身份完整迁到 `~/Download/Vesivo-Signing-20261125`，私钥不再留项目内；Git从当前源码移除公开DER，和Orbit一样仅固定公开指纹，原公开DER提交历史保留。以下有关最初项目内位置/公钥DER的记载属于迁移前截点，不是当前操作引用。临时Keychain许可问题暂停，当前未执行签名、安装或真实服务。参见 [最新材料记录](signing-materials-location.md)。

## 范围改变与参考事实

Orbit当前 `scripts/package-self-signed-macos.sh` 使用真实自签名身份和固定证书指纹，在GitHub-hosted Mac临时Keychain内签名、封装/检查DMG；不是ad-hoc签名，文档明确自签名不代表Apple公证。其脚本会调整用户Keychain搜索列表，不能直接照搬到本机。Orbit为只读参考，不复制其品牌、私钥或GitHub secrets，不触发它的CI/发布。

Vesivo采用独立的固定自签名公钥指纹，保留Node/CLI原始来源锁、由内到外签名顺序、最小权限、最终资源摘要与编译内manifest。主应用、Node、CLI及DMG须使用同一明确身份并真实核验，拒ad-hoc、过期/错证书、权限漂移和篡改。自签名没有Apple Team/公证票据/默认Gatekeeper信任，不伪造对应值或把Apple公证记为passed。

原第2项改为真实自签名验收，原第3项改为自签名DMG与摘要封存，Apple公证按本人决定移出必要范围。原第1项仍须实际签名后启动校验。原第9项macOS15实测明确移除，记录removed_by_owner，不记通过；最低系统声明15.0暂保持，实际兼容证明限于本机实测。其他首次安装/连接、生命周期、sleep/wake、独立验收和main门槛不自动豁免。公开push/tag/Release/渠道切换仍未授权。

## 信任顺序和协议

新增schema4/phase4 manifest，release.protocolVersion2，明确signer.kind=self-signed、证书SHA256/SHA1和subject；主程序编译内config签名pin与release signer完全相同。schema1/2历史原始锁、schema3/Developer ID协议继续保持严格分支，不把空Team或临时签名塞入旧协议。

先验原始archive/binary，再签Node/CLI，再计算最终资源摘要并编译原生主程序，最后签外层app和DMG。self-signed分支不提交Apple、不staple、不要求spctl报Apple接受；记录实际Gatekeeper评估及用户批准情况。原始下载锁不变，签名后的资源摘要另列。复制/封装后按最终字节验证，资源树不豁免额外目录或符号链接。

证书是Vesivo专用RSA3072自签名代码签名叶证书，CA:false、仅digitalSignature/codeSigning用途。项目内加密私钥/加密PKCS12及密码引用位于忽略的`.local/self-signing/vesivo-20261125/`（目录700/文件600）；仅公钥DER及指纹进入Git。没有导入Keychain、改系统信任或默认Keychain。创建时LibreSSL对相同passin/passout文件的双行消费导致一次PKCS12失败，已分离受保护密码引用；不适用的CA链verify诊断保留，最终用X509自签名、用途、有效期及私钥公钥匹配核验，没有给证书增加CA权限。

本机暂时没有代码签名身份。实际本机签名仍需项目内临时Keychain；其创建可能临时加入用户搜索列表，这属于项目外影响，待具体签名脚本与目标可审阅后取得明确许可。不得偷偷创建/信任全局证书、改变默认Keychain、关闭Gatekeeper或移除隔离属性。首次系统对该应用的批准由本人处理。

## 6、7、8的真实验证

本人选择API `https://us-la-2.node.orivelle.powerbyte.io/v1`、模型 `gpt-6.1-luna`，只作为本轮验收配置，不硬编码为产品依赖；密钥通过GUI或本人提供的安全引用输入，不进入聊天或Git。实际API/Codex调用、必要本人飞书核对及Keychain读写在最终签名产物和隔离数据计划固定后，采用新的具体次数/token阈值与停止条件。旧用量/冻结不改。

升级只使用合成代表数据，保留旧0.3.0原包与所有旧工作树；不把生产旧库当样本，不复制共享登录token。真实Keychain访问用专用测试服务，实际系统弹窗由本人处理；模型服务替身只能证明凭据/恢复，不冒充第6项真实API。
