# Windows x64 候选安装包

当前仅供 Windows 11 x64 [工程验收](../testing/windows.md)。未提供公开安装包或应用内更新。候选版使用独立的桌面目录和[飞书专用服务](../architecture/feishu.md#windows-专用账户)。同一台电脑上共用一份程序，每个获准用户有自己的服务和凭据。

## 通过 Actions 获取测试包

测试电脑需安装系统级 [WebView2 Evergreen Runtime](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution)。可直接使用核验过的 `.exe`。若从 [Actions](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts) 下载，先解开外层压缩包，再用 [7-Zip](https://www.7-zip.org/) 和单独收到的密码解开 `Vesivo-Windows-x64.zip`。对照 `candidate.json` 及构建任务摘要中的 SHA-256 核对安装包。不要公开转发安装包或密码。

[独立测试工作流](../../.github/workflows/windows-test-installer.yml)只生成未签名的 `0.0.N` 工程版。在一次性 Windows 主机上验证同一份安装包的普通账户启动、第二用户登记、卸载和重装后，仅保留加密压缩包、加密的密码和无路径的构建回执 7 天。不会创建正式标签、Release 或修改更新清单。

### 维护者交付步骤

在专用工作树中执行，测试电脑无需执行以下命令。

1. 运行 `node test/windows/packaging/share.mjs request`，保留本机 `.local/windows/recipient.pem`。私钥和解密后的密码都不得提交或填写到 Actions。
2. 在 `develop` 上手动运行 Windows test installer，向 `recipient` 传入上一步输出的公钥。工作流开发分支 `feature/windows-test-installer` 另支持带 `Vesivo-Test-Recipient: <公钥>` 尾注的推送。
3. 下载并解开外层附件，用 `node test/windows/packaging/share.mjs password <password.enc 的路径>` 生成本机 `.local/windows/password.txt`，经私下渠道交付。已有私钥或密码不会被覆盖。

## 在 Windows 本地构建

在专用的 Windows x64 工作树中使用完整 Git 历史、无正式标签的干净提交、PowerShell 7、[项目 Node](../../.node-version)、[Rust MSVC 工具链](../../rust-toolchain.toml)、Visual Studio C++ 构建工具和 Windows SDK。电脑已经安装的飞书 CLI 和 Node 都不参与日常运行。

从仓库根目录执行。未签名工程包须显式选择 `-UnsignedEngineering`，最后一行应返回 `True`。

```powershell
npm ci --no-audit --no-fund
cargo fetch --locked --target x86_64-pc-windows-msvc
$candidate = ./tools/windows/package.ps1 -UnsignedEngineering
$candidate.Installer
$candidate.Receipt
(Get-FileHash -LiteralPath $candidate.Installer -Algorithm SHA256).Hash -eq $candidate.Receipt.sha256
```

[构建脚本](../../tools/windows/build.ps1)使用[公共版本规则](../../tools/version.mjs)，在 `.local/windows/` 下新建独立暂存目录，候选版本为 `0.0.N`。根目录的 `config/release.json` 保持原样。[打包脚本](../../tools/windows/package.ps1)校验宿主和工作进程为 x64，使用校验过的 [NSIS 3.11](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.11) 生成安装包和 `candidate.json`。NSIS 引导程序本身为 32 位，程序和服务使用 64 位目录与注册表。

- [Windows 资源](../../tools/windows/prepare-assets.ps1)绑定工作进程、[官方 CLI 和许可证摘要](../../config/windows-assets.json)。替换任一文件后必须重新生成清单和宿主。
- [第三方许可](../../tools/windows/notices.mjs)从 Windows 依赖图和锁定的原始包核对正文。与 macOS 共用已审核的依赖和许可证，不改变 macOS 的发行文件清单。
- 如需验证企业代码签名，使用 `-SigningThumbprint` 和 `-TimestampUrl` 取代 `-UnsignedEngineering`，提供当前用户证书存储中的代码签名证书指纹及受信任的 HTTPS RFC 3161 时间戳服务。须有对应的私钥使用权限和 Windows SDK [SignTool](https://learn.microsoft.com/windows/win32/seccrypto/signtool)。工作进程先签再封入资源，随后签署宿主、卸载程序和安装包。保留飞书官方二进制原样。托管验收不接入任何真实证书或更新密钥。

## 安装和恢复

1. 从准备使用 Vesivo 的普通桌面账户双击安装包。核对 UAC 请求和显示的目标账户，允许管理员完成安装。日常启动无需提权。静默部署由已提升的管理员运行，参数为 `/S /OwnerSid=<已核实的桌面用户 SID>`。其他用户需要单独登记。
2. [安装器](../../tools/windows/installer.nsi)将程序放在 `Program Files\Vesivo`，在公共开始菜单创建 `Vesivo.lnk`。主程序通过路径、参数和 `app.vesivo.client` 识别自己的[通知快捷方式](https://learn.microsoft.com/windows/win32/shell/enable-desktop-toast-with-appusermodelid)。用户数据位于当前账户的 `%LOCALAPPDATA%\Vesivo-Engineering`。请勿设置 `VESIVO_DATA_DIR`。
3. 升级或修复前，先让所有用户退出 Vesivo。[安装事务](../../crates/vesivo-worker/src/windows/admin/setup.rs)与[服务清单](../../crates/vesivo-worker/src/windows/admin.rs)仅由管理员和系统管理。程序切换成功且各用户的注册均核对无误后才清理旧程序。安装中断后，用同版或更高版本的受信安装包重试。旧文件不完整时，服务保持禁用，修复后再恢复。遇到陌生文件或服务时先确认其来源，避免直接删除。
4. 常规卸载移除所有用户共用的程序、快捷方式和服务注册，保留用户配置、消息与凭据。若要清除，请在卸载前让各用户分别在「设置 → 数据 → 管理数据」中确认。缺少专用服务时先修复安装。不要手动删除服务账户的系统配置、注册表配置单元或其他用户的资料。

## 共用更新清单

[清单读取器](../../src-tauri/src/update_manifest.rs)沿用 GitHub Release 的 `release.json`。历史 macOS 单平台清单仍可用。双平台清单按 `darwin-aarch64` 和 `windows-x86_64` 选择各自文件，Windows 使用 `Vesivo-vX.Y.Z-windows-x86_64-setup.exe`。两份签名分别绑定版本和文件名，下载资产还需匹配仓库、标签、地址、长度和 SHA-256。工程版 Windows 的[联网更新入口](../../src-tauri/src/updates_windows.rs)保持关闭。

### 保持旧版 Mac 可升级

- 1.0.0 仍依靠[固定的 1.1.0 清单](build-and-release.md#更新资产与发布核对)完成数据接管。1.1.0 至 1.2.9 的旧客户端只接受单平台清单，并优先选择当前次版本的最高补丁。
- `v1.2.10` 的 macOS 源码已包含新读取器。启用双平台清单前，须核实旧客户端可选到只含 Mac 资产且带新读取器的最高 `1.2.x` 补丁。双平台清单从后续次版本开始使用，避免更高的 `1.2.x` 补丁绕过过渡版。
- 在含完整历史标签的工作树执行 [`node --test test/windows/release/shared-manifest.test.mjs`](../../test/windows/release/shared-manifest.test.mjs)，核对正确顺序、过渡版缺失及更高补丁过早启用双平台等场景。这是离线兼容检查。

[正式发布工具](../../tools/github/release.mjs)仍只接受 macOS 文件。开放 Windows 下载与更新前，还需[本人实机验收](../testing/windows.md#本人实机验收)，明确正式数据目录、签名、更新公钥和发布授权，验证正式候选升级与失败恢复，再调整发布文件清单和联网开关。
