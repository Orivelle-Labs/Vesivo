# build17 签封候选与待验项

2026-11-27。1.0.0/build17已在项目内签封，尚未安装或启动。冻结source `f238a07007678e2a8a749c33eb98274025daa93e`、tree `48e04cec6477bef77685938641274a8d47fdbfda`；Native SHA256 `193a10bfd7824d6ed5b31c74b1a9a50649dedeec4ef4c5d04f338d2b155329d9`，manifest `8f49e0f543e10ee808ca3b8da6bd1d740de95743cd5ce56c071b62d4f994a5be`，candidate-18最终DMG `8797d4d93ed04463d2e776efc8cbe990ccb6690a707451074c6fcfd51bd1a99a`。沿用同一专用自签证书，未公证。

Root封装31步含30项必需exit0及Gatekeeper观察exit3；临时签名链清理、清理后严格验签、随包Node/V8/SQLite、CLI1.0.100和最终容器比对通过。A对新App/Node/CLI/DMG四项只读严格签名、双pin及最小权限，34文件/16目录/27资源/18份worker来源完成[有限非作者包装核对](native/build17-artifact-independent-review.md)，0实质问题。A是Native作者，此处不作其Native源码独立验收；Root的smoke、链清理和容器挂载事实保持Root归属，A未重跑这些操作。

已包含[期限提交边界修复](follow-expiry-commit-source-status.md)：C实际SFC合成回归11项及typecheck通过，B固定源审通过。其余Native/worker、schema、数据路径、凭据service、隔离和预算语义保持。真实WebKit事件及build16失败的唯一因果未证明，也未将源码修复等同于安装后保存成功。

当前仍使用build16及刚关闭流程的80项冷备前像；模型5/14、57833未知冻结、飞书13/13、身份23/24保持。新CLI版本smoke仅构建进程累计16→17，不是连接或模型调用。build16已关闭许可不重开；build17安装、实际保存期限及API工具闭环依[新的具体增量计划](build17-next-real-acceptance-plan.md)另行批准后推进，Codex动作和外部写入均0。

当前候选的Native启动/资源加载、安装保持、GUI期限保存及API仍未实测；Codex、干净用户/真实下载、完整0.3凭据升级、无兼容SDK环境和真实tray/sleep等缺口保留。最低15.0仅声明，15实际测试已由本人移除；main及公开发布保持关闭。安装升级与模型/工具验收分别取证，签封完成不代表完整首发目标完成。
