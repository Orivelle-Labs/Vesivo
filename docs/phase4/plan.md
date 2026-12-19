# 首发执行计划与完成矩阵

第四阶段目标按 `goal-mode-prompt.md` 执行；本文件保留启动计划和矩阵，不是完成声明。最新执行结果以 `closeout.md` 和 `evidence/phase4/acceptance.json` 为准。默认 1.0.0 / build 1、arm64、macOS15+、Developer ID + 公证 DMG、手动覆盖升级。首次创建/两种模型/最低系统/签名公证/sleep 均是必要项；第三阶段暂缓不继承。

## 最少必要检查和顺序

1. 已核对 develop `5d3bda6`、历史来源与所有旧工作树；主仓干净。旧 phase2-native 的未跟踪 Cargo.lock/gen、旧 phase3-ui 的 node_modules、旧预览 previews 保留，未清理。当前本机 macOS27.2.1/arm64。
2. 提交发行 ADR、公共契约与所有权后，主＋三子 agent 在独立分支/worktree 并行。先完成来源/签名脚本、确定迁移/首次连接问题、最小 UX/说明与必要离线验证。
3. 主显式 no-ff 集成，运行 540 既有回归＋必要新增、三历史 gate、前端检查及受影响 Rust 检查。交叉源码审查，修复后只重验受影响范围。
4. 取得指定 Developer ID/Team、公证 profile 和本轮访问/提交许可，完成真实签名公证与最终产物封存。CLT 已可定位 notarytool/stapler；默认 Xcode 未接受许可，不替本人处理。既有项目缓存可复用。
5. 在本人批准的真实测试用户和 macOS15/较新系统验证最终字节：默认保护/分发来源、首次 GUI 连接、两模型、0.3.0升级/凭据、原生生命周期和正常 sleep/wake。真实调用先具体有界批准，不继承旧额度。
6. 本人随后明确证书暂缓设缺口：源代码/离线/工程构建和独立复核通过后，先显式集成工程增量至本地develop，保留首发矩阵开放。最终签名产物/真实必要项及非作者验收全通过后才本地main收口。准备具体公开计划供本人最后决定，不 push/tag/Release/公开上传。

|必要项|证据级别|当前状态/完成条件|
|---|---|---|
|540回归、历史gate、类型/构建/Rust|offline / local_service|待本轮运行；必要保护不减|
|来源锁与签名后manifest、篡改/目录/逃逸拒绝|static / offline / signed_native|待实现并在最终签名包验证|
|Developer ID、必要entitlements、Hardened Runtime、时间戳|real_apple_signing|待指定安全引用与许可，真实校验各代码项|
|Apple Accepted、日志、app/DMG staple/validate|real_apple_notarization|待真实提交与最终摘要|
|干净用户DMG安装及GUI首次开通|real_macos / real_feishu|待未配置Vesivo用户、分发/隔离来源及本人官方确认|
|无兼容Codex时API实际推理/只读工具回合|real_model / signed_native|待API安全引用、服务范围与新额度|
|精确支持Codex实际推理/只读工具回合及回收|real_model / signed_native|待本轮明确访问/用量范围|
|0.3.0升级、非活动密钥及unknown/额度保持|offline + real_macos / keychain|合成检查与真实签名安装升级须分别完成|
|macOS15及较新系统、单实例/菜单/退出|real_macos|当前仅27.2.1；待15实际环境|
|实际无活动及有界活动sleep/wake|real_macos|未运行，需本人正常操作和有界计划|
|普通用户说明、定稿视觉、许可证、隐私检查|static / offline / native|待实现；不编造主体/域名|
|非作者审源码/最终字节、develop/main对应|independent_review / git|必要真实项未齐之前不宣称首发完成或合main|

旧未知冻结63418仅历史对照；本轮模型/飞书/Keychain/Apple提交/安装调用初始为0，旧许可保持关闭。没有证书或测试环境时继续独立实现，所有真实项保持 not_run，不以临时签名、模拟公证或改阶段名代替。
