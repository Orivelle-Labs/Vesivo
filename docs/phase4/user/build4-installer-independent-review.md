# Build4 私有安装 operator：独立源码审阅

C 非作者只读审查主工作树的 `.local/phase4-acceptance/install-build4.mjs`。首次源码为 49 行、4458 字节，SHA-256 `fb8557bcb8160dba56673a891da91145e408cbb70a09e3dca1765dd88bb9fc18`；未执行副本保留在 C 项目 `.local/phase4-build4-installer-review/operator-first.mjs`。辅助只读核对冻结源 `8000904bf4e0347bd430bd9fc6d607c97171aa23` 的 `tools/phase4/integrity.mjs`，确认 inspectApp 默认严格验签、固定源/manifest/pin、完整文件与目录检查没有在该调用中关闭。该审阅不启动 App、SDK、安装或签名，不读真实数据库、登录配置、Keychain、整机日志或尚未封存的 candidate 文件。

主替换链符合目标：显式 reviewed binding 与 artifact receipt、source、manifest、native、DMG 摘要逐值对应；最终 DMG 只读挂载，ditto 保留 resource fork/extended attributes，无删除隔离属性命令；staging 通过 inspectApp 严格检查且文件清单与封存相同后，才在同一文件系统 rename 保存旧 build3，再 rename 新包。新包 rename 失败时尝试还原旧包；失败也不覆盖唯一旧包。安装脚本不执行认证、模型请求或数据清除。封存未完成时不运行检查，不使用旧候选摘要替代 build4。

首次审阅提出两个需补齐的脚本前置，以及一个卸载健壮性建议：

- C-I-01：初稿 stopped() 只匹配安装 App 的 Native/随包资源进程，单独不能证明 App 目录外自有 Codex 也为零。主确认本次固定 build3 实例从未启动 Codex，拟绑定该实例受控 actions/ledger 和正常退出 convergence 收据，并保留当前 Native/worker 零检查；不扫描、清理宿主 Codex。
- C-I-02：初稿只检查 prepared 的两个冷备布尔结果，未检查冷备仍存在、无别名及当前完整 inventory 与已审列表一致。主拟绑定 prepared/inventory 文件摘要，并只检查备份字节 inventory，不重复读数据库。
- C-I-03：初稿仅在 attach command 完全返回后置 mounted=true；attach 已生效但超时或写日志失败时，finally 可能不清理。主拟先记 attempted，对本次固定 mountpoint 检测并有界卸载，保留首个错误。

主已提供固定修正版：83 行、7508 字节，SHA-256 `92aac8fd0d5909b21dcf0b7971b05865af684d980fd9a301deea33c9897b12ef`。C 只读逐项复核后关闭以上三项：第 45–49 行将 prepared/inventory 双摘要绑定并要求当前完整备份 inventory 相等；第 50–59 行明确限定这次从未启动 Codex 的受控实例，绑定正常退出/controlled ledger，检查三项 Codex 计数零，不扫描或清理宿主 Codex；第 63–83 行在 attach 前标记尝试，finally 只对本次 mountpoint 有界卸载并确认设备号已回到父文件系统，保留首个异常，成功输出置于清理后。

C 另只读核对显式 reviewed binding SHA `38ef9fd5127c470ddf824067f803de5f1bd9b35bb19bb96500c3c5d64c3a9b51` 及其指定的安全收据摘要。冷备根目录确实存在、是目录且无链接/别名；正常退出收据记录收敛与剩余自有进程空，bound ledger 三项 Codex 计数为零。这些退出/实际冷备内容结论仍属于 Root 原收据，C 没有重新查询宿主进程或读取真实数据库。当前备份文件逐项字节检查是 operator 执行时的门，C 仅核对此源码门，不声称已代它读取备份。

最终源码审范围内 0 个未关闭实质阻塞。安装脚本在 C 审阅期间未执行；真实安装和新 build4 的 GUI、认证、模型、生命周期仍由后续各项证据证明。C 后续获准的一次封存产物静态核对另见 `candidate-05-build4-static-review.md`，与此 operator 源码审分开记录。

后续处置：Root 明确不执行 build4 安装，将因 B 新确认的已存配置恢复缺口制作 build5/candidate-06。该产品路径缺口不在本次安装门源码审范围，不能用本记录抵消；此处只保留固定 build4 operator 的审阅结果。后续版本须重新绑定自身参数与最终产物，不能延用 build4 摘要冒充新包通过。

精确源码摘要、初始发现及最终窄复核状态记录在 `evidence/phase4/ui/build4-installer-independent-review.json`。
