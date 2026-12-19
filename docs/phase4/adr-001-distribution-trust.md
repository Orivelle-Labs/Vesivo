# ADR 005 — macOS 首发签名与资源信任顺序

采用，2026-11-24。实现从干净 develop `5d3bda6c8fd355140cd0cd638fb6fd6eb3023a74` 开始；不覆盖第三阶段交付或旧工作树。首发拟用 1.0.0 / build 1、Apple Silicon、macOS 15+、Developer ID Application、人工安装/覆盖升级的公证 DMG。版本是候选身份，不表示发行验收已完成。标识、规范数据路径和 Keychain service 派生规则不变。

## 有序构建及信任链

1. 干净且已提交的源码、根依赖锁和 `config/release.json` 确定来源。校验既有官方下载 archive 和解包后的原始 Node/CLI SHA-256；不改 `runtime-lock.json` / `cli-lock.json` 的上游含义。构建只用项目内资产、依赖和缓存。
2. 在全新项目内 staging 目录准备相同的 18 份审阅 worker 源、许可证及原始来源锁。先对两份嵌套 Mach-O 分别使用明确的 Developer ID 身份、时间戳和 Hardened Runtime 签名；不使用 `--deep` 签名，不导入/导出证书或改变默认 Keychain。
3. Node 只保留 V8 实际必需的 JIT entitlement；CLI、Rust/WebView host 分别采用最小权限。WebKit 自有进程的 JIT 不构成给 Rust host 放宽权限的理由。具体权限须由源码/工具和最终运行证据验证，不能把全套宽松权限分发给每个文件。
4. 对签名后的**最终资源字节**生成 schema 3 / phase 4 manifest。其 release 元数据保留上游二进制摘要、签名 Team/身份引用、版本/build 和源码提交。`files[].sha256` 仅表示最终发行资源摘要。原始来源摘要与私有签名后摘要是两种不同证据。
5. 将该 manifest 编译进原生主程序，再构建无自动重签嵌套资源的 `.app`。业务 IPC 继续 schema 2 / phase 3；发行资源协议与代理能力阶段分开。最终资源清单必须逐字节对应编译内 manifest，拒绝篡改、额外文件、逃逸、符号链接及 PATH/源树/Vite 回退。schema 1/2 历史规则与回归保留。
6. 逐项复核主程序/Info.plist/资源后只签最外层 `.app`，不递归重签 Node/CLI。外层签名前后校对内嵌资源摘要不变；主程序必须 Developer ID、Hardened Runtime、安全时间戳，禁止 get-task-allow。资源目录不接纳任意签名旁文件；外层签名只准确定义的 `Contents/_CodeSignature/CodeResources`。Apple stapler在app中另写 `Contents/CodeResources`（已核本机官方man页）；未装订清单禁止该文件，Accepted且validate成功后只准新增这一个普通非执行文件并冻结其摘要，其他字节完全不变。不忽略整个目录。
7. 通过 `notarytool` 提交已签应用归档，要求实际 Accepted、获取并检查 notary log，再对应用副本 staple/validate。保留签名原app和提交原件不变；每次明确恢复的装订尝试从同一已Accepted原件创建新副本，保留中断副本，不以未知变化回填成功。DMG 包含已装订 `.app`、Applications 安装引导、品牌及普通用户说明；封装后签名、公证该DMG，再对副本staple/validate并立即冻结装订后摘要。封存前后均与该摘要相同，并验证容器内app票据和根指南字节。每一步失败即停，保留首失败和 Apple submission ID；上传成功不是公证成功。
8. 最终装订/封装完成后生成 app 全树清单、DMG SHA-256 和签名/公证关联。后续验收绑定这些最终字节，不重包沿用旧验收。带时间戳签名不承诺逐位可复现；承诺源码及上游资产可追溯、步骤可重跑。

## 安全引用与外部边界

签名参数采用本人指定的证书 SHA-1 / Team 和可选既有 Keychain 路径；公证采用本人准备的 Keychain profile。脚本不接受聊天中的密码、私钥、p12 或 API 密钥，不改全局工具配置、系统保护、登录或外部 Codex。实际凭据访问、Apple 上传、Applications 安装、测试用户环境及真实账号/模型调用需本轮明确范围；离线准备不等于这些操作已获授权。

本机 Codex 为可选外部依赖，继续精确路径/版本、主体/配置/指令来源和沙箱核对，不拷贝、重签或重置外部程序。API 模式须独立成立。无自动更新服务，不新增遥测、账号平台、守护进程或新平台。

## 当前核对的官方依据

2026-11-24 查阅 [Apple 签名顺序和 Developer ID](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac/)、[公证要求](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution/)、[notarytool/stapler 自定义流程](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow) 和 [Tauri 2 macOS 签名](https://v2.tauri.app/distribute/sign/macos/)。采用逐项由内到外签名、按执行文件分配权限、正式时间戳与 Hardened Runtime；不照搬其全局 Keychain/CI 示例。实际使用锁定 Tauri CLI 2.12.2、Rust Tauri 2.12.3 的本地实现核对打包行为。
