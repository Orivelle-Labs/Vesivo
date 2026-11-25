# 自签名候选的具体执行范围

2026-11-25最新更新：本人纠正目录为Downloads，已自行迁移，并明确“现在可以继续推进”。主已核对 `~/Downloads/Vesivo-Signing-20261125` 的身份及700/600权限不变，旧位置不存在；Git仍仅留公开指纹。按本文件此前已给出的具体范围恢复签名探针和候选封装，使用同一临时Keychain边界，不增加信任、安装或真实服务动作。参见 [材料位置与核对](signing-materials-location.md)。

## 本次待执行的签名与封装

工具为 `tools/phase4/self-signed-release.mjs`。先在新的 `.local/phase4-self-signed/signer-probe-01/` 仅编译、签名及执行一个返回0的探针，检查本机确实接受固定证书的代码签名。探针通过后，在新的 `.local/phase4-self-signed/candidate-01/` 构建1.0.0/build2：验证原始资产、签Node/CLI、生成最终资源manifest4、编译主程序、签App、封装并签DMG、只读挂载比对最终容器，然后卸载。首失败原件保留，不覆盖旧产物。若必须改源码，重新审查受影响范围，使用新的run，不沿用旧产物成功证据。

证书安全引用改为 `~/Downloads/Vesivo-Signing-20261125/`，调用时用完整绝对路径。仅使用本人该目录中已加密的PKCS12与密码文件，私钥不再留项目目录；聊天、Git、命令记录和普通日志均不包含密码/私钥正文。证书SHA256仍为 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`，没有重建身份。

每个run在自身目录建立唯一 `signing-<UUID>/vesivo.keychain-db`，导入上述专用身份，授权 `/usr/bin/codesign` 使用该临时身份。macOS创建Keychain可能将该项目路径暂时登记到用户搜索列表，这是本步骤唯一计划中的Keychain全局元数据影响。脚本不设置默认Keychain、不导入信任、不改变系统安全策略；结束或失败均仅删除自身临时Keychain，并核对默认Keychain、原有搜索项仍在及临时项已消失。并发添加的无关项保留，不回写旧的整个搜索列表。清理不能确认时失败，不输出成功产物收据。

DMG挂载点位于该run的 `verify-volume/`，只读、无Finder自动打开，核验后卸载。运行签名Node的V8/内存SQLite探针和CLI固定版本探针，不启动Vesivo GUI，不连接真实账号或读取共享登录。

本步骤不安装到Applications，不写真实Vesivo数据目录，不操作模型凭据，不调用API/Codex/飞书，不向Apple提交，不触发CI或公开上传。Gatekeeper只作只读评估并保留实际结果；自签名不冒充Apple公证或默认信任。

## 最少完成条件

1. 代码和固定公钥经非作者交叉审查；受影响的协议、身份、旧规则定向测试通过。
2. 真实探针签名通过，证书/标识/Runtime/entitlements与固定策略一致。
3. 最终App、内层Node/CLI及DMG签名均绑定同一专用证书，原始来源锁不变；最终manifest与容器内App字节一致。
4. 仅在临时Keychain已清理后记录artifact.json。此状态仅为签名封装完成、实际GUI及第6/7/8项验收待做。

第6/7/8的真实运行另以最终产物摘要、隔离数据路径、受控会话和本轮新调用次数/token阈值列出可审阅步骤。API已选 `https://us-la-2.node.orivelle.powerbyte.io/v1` / `gpt-6.1-luna`；密钥由本人通过GUI或安全引用提供。原始第三阶段许可及冻结账本不继承、不重置。升级使用合成代表数据，保留原0.3.0应用与所有旧worktree。
