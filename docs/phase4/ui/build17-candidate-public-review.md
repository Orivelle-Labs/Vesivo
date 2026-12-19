# build17 候选公开映射有限复核

固定 Root `2242e241c4e95997d506bef95acce5a3c493e2d5`（parent `9fc3eb4`）的12份变更，结论为0项未关闭实质问题。当前矩阵 SHA256 `ec2e041b31d17cb66876e35bd52fb8121f1c73b4d567e5dd28b6a21d506affca`；[历史16矩阵](../../../evidence/phase4/history/build16-before-build17-candidate-acceptance.json)与 parent 的原矩阵字节相同（`dae491d829596e7d53e9da38b27680779227b838350a0de79a823bfc6ed5608c`）。逐文件摘要见[收据](../../../evidence/phase4/ui/build17-candidate-public-review.json)。

8份新侧车统一绑定冻结 source `f238a07007678e2a8a749c33eb98274025daa93e`、tree `48e04cec6477bef77685938641274a8d47fdbfda`、build17/candidate-18。四项严格签名、同叶证双pin、34文件/16目录/27资源/18份worker来源对应 A 的既有包装审；30项必需退出0、spctl退出3、构建smoke、签名链清理及容器挂载仍归 Root，C未重新验签或挂载。未公证、未证明默认首次打开，A也未被描述为其Native实现的非作者。

C的11项回归仍为实际SFC/Vue/Pinia加替身DOM/Toggle/IPC（5新+6旧，首红1与绿例重叠不累计），B `08a85a…`负责其非作者源审。本次仅审Root映射，不复审C自己的UI实现，不把合成回归当WebKit现场事件或build16失败的唯一因果。

当前17的resources、upgrade、macos_newer、lifecycle、API及Codex均为 `not_run`；installedArtifact和installedLocalContext逐值保留实际16。模型5/14、未知冻结57833、流程13/13、身份23/24及逻辑凭据8保持；构建CLI累计16→17仅新增一次版本smoke。16失败时关注期限null、清理后的有效期限、已关闭许可和此前单次本机readable均保留，readable未提升为API或工具往返通过。

[新计划](../build17-next-real-acceptance-plan.md)的摘要为 `41bdeb766e4104c0ec642d4fcbc6d077c7c1e2da558e12d31d0a53521e86b5ab`。安装/启动/实际保存和API均未批准或执行；申请流程14、身份25，现授权仍13、24，全局模型14不再增加。算子准备及其后续审阅不在本截点范围内，本复核不授新许可，完整目标、main和发布仍未完成。

仅核公开文件与5份明确允许的Root摘要元数据，未打开其私有引用、实际账本、DB/auth/profile、库存或冷备树；未运行App、SDK、系统操作、测试或gate。Root原有non-gate `ok=true/complete=false`及12直接引用检查保持Root归属。复核只读脚本初次误用不存在的JSON键，纠正为 `actualCallCounting` 后仅继续未完成项，未产生产品失败或重跑实测。
