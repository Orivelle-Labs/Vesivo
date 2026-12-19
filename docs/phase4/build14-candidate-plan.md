# build14 期限草稿修复候选

以本地develop `7e723fb0097a631e1a6785f8bc1ee4537d590269` 为基线。本轮只把已完成的关注期限草稿修复封装为新的可审阅候选：原作者14f21、非作者审查15ede均保留。固定版本1.0.0/build14，仅release.buildNumber与Tauri.bundleVersion从13改14，bundle ID、最低15声明、Native业务行为和同一证书pin保持。

沿用[已批准自签名执行范围](self-signed-execution-plan.md)及Downloads安全引用，新run为`.local/phase4-self-signed/candidate-15`。仍只在本run建立唯一临时签名Keychain；可能临时加入搜索列表，finally删除自身项目链并核对默认/原搜索项保持，清理后再严格校验。不得输出私钥或密码，旧App、candidate-14、运行数据、完整冷备和账本均保留。

最少检查是：精确源码/测试摘要与已核6个实际SFC离线目标、typecheck及B非作者审查一致；无新行为的Native/桥旧结果只作历史来源，不重复重跑。先提交冻结源，再沿既有离线locked流水线编译、签App/Node/CLI/DMG、校验manifest和最终容器，最后由非作者核对最终字节与来源。已变化的候选执行必要签名、随包Node/V8/SQLite和CLI固定版本smoke；它们不属于飞书账号或模型调用。只读最终DMG挂载验证后卸载，Gatekeeper保留实际结果，不变更信任或隔离。

本候选不宣称修复API凭据调用超时，也不能追溯build13关注expiry=null的具体原因。真实API最后一次仍为13的60047ms vault_call_timeout；累计模型5/8、未知冻结57833，飞书12/12、身份22/22，无新增真实额度。三个剩余总模型槽不足以同时完成API/Codex各两个新回合；下一次具体实测须重新核对分配及停止条件，不能挪用未用回合重试。

本轮不安装或启动Vesivo GUI、不操作真实API凭据、账号/SDK/模型或宿主配置，不进行Apple提交、main收口、push/tag、上传或公开发布。构建、签封和独立核对完成后，准确记录“候选已生成，安装及真实验收待定”；已安装13和它的失败/撤销证据不提升为14通过。安装和实测方案必须等确切新产物可审阅后再列出。
