# build22 候选状态

后续实际状态：同一封存字节已安装，重新关注与本机资源运行通过，首个 API 尝试中断且用量未知，已退出并冷备；见[实际执行结果](build22-api-result.md)。以下保留签封时截点，「未安装」和「待批准」不代表当前状态，候选机器记录原字节保持。

2026-11-28。**自签名 App/DMG 已封存并通过独立静态包装复核，尚未安装或启动。** 当前安装仍为 build21，已完成本轮正常退出、全部测试范围撤销和冷备；原生 API 尚未开始。

build22 修复未关注且期限已过期的会话无法重新关注的界面路径。本人可编辑未来期限与读取设置，再明确选择「保存并关注」；该路径不接受空、无效或过去的期限，保存后保持会话暂停。后台未来期限校验不变，不自动建读取许可、恢复策略或推理。源码新增1项与必要既有11项 SFC 回归及类型检查通过，非作者固定源码审查0项未关闭问题。实际 WebKit 路径仍待安装后验证。

冻结源为 `26ed4d26551cd091cf8edcf0443b6e143d854fc9`，树为 `18198fa7c66a015c494cec95f0480822f28b86ca`。产物位于本工作树 `.local/phase4-self-signed/candidate-23/`：

|产物|SHA-256|
|---|---|
|Vesivo-1.0.0-build22-arm64-self-signed.dmg|`09aa199ca887a0d7a23f916bfa1131f5fa0bf39d1cbf229c982a7049eebd0aca`|
|Native|`b0e3e6f5af3dedbcfa48d65b5fd57d0f965db4dc32e280282bd1d5841d741453`|
|资源 manifest|`5d35909ea582ca1d6d4e011dc6c46ee56c6cc2d4227f967a886227f5b9036e85`|

31步生产完成，签名 Node/V8/SQLite、随包 CLI 版本、最终只读容器字节比对与卸载、临时签名钥匙串清理后严格验证通过。构建专用 CLI 版本进程累计22。独立复核34文件、16目录、27资源、18份未变 worker 源及四项严格签名，首轮0项未关闭问题。Native 实现及包装工具未改，保留原有 Native 源码审查归属。Apple 公证未执行，Gatekeeper退出3符合当前自签名状态。

构建与复核新增 Native 启动、真实飞书及模型调用均0。模型保守12/18、已报2,627、未知冻结112,004与停止阈值131,072保持；同范围模型额度不重复申请。飞书流程19/19已用完，新[接续计划](build22-next-native-api-plan.md)仅待追加1次已有连接恢复及身份上限1。其余首发缺口保持，未合 main 或公开发布。

机器记录见[候选](../../evidence/phase4/build22-candidate.json)、[独立静态复核](../../evidence/phase4/native/build22-independent-static.json)、[源码修复](expired-follow-reauthorization-source-status.md)及[build21 实际收尾](build21-installed-api-checkpoint.md)。
