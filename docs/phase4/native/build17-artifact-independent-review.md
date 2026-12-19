# build17 新封装产物有限复核

结论：0 个实质问题。仅独立核对 Root candidate-18 新封装，冻结来源 `f238a07007678e2a8a749c33eb98274025daa93e` / tree `48e04cec6477bef77685938641274a8d47fdbfda`。A 为 Native 实现作者，本记录不作为其自身 Native 或 C 期限修复的独立源码验收。

实际字节与 artifact/manifest 三摘要、1.0.0/build17、arm64、最低系统15.0声明一致。正常 macOS 权限下只读核 Node、CLI、App、DMG 四项原 strict 签名：证书双 pin、自签名用途及最小 entitlements 均合；仅 Node 有 allow-jit。34 文件/16 目录、27 资源及18份 worker 冻结 Git 来源逐项相符；磁盘 manifest 等于编译内文本，原始上游锁与签名后摘要保持分离。Guide/Notices 摘要绑定保持。

核对 Root 保存的31步（30项 exit0，Gatekeeper 观察 exit3）、Node V8/SQLite、CLI1.0.100及构建日志和清理后验签材料；未重跑这些 smoke/build。临时链清理、默认链/信任未变，以及 DMG 挂载/内 App 相等仍归 Root 执行材料。本次未新增挂载，DMG 最终摘要与签名由 A 只读核实。Gatekeeper 未接受、未公证、未公开分发的状态保持。

实际检查首轮 exit0，未重验。准备期误读不存在的旧 entitlements 文件名，已在验签前依 release config 使用 cli.plist；不记为产物或签名失败。未启动随包 App/Node/CLI/SDK/原生探针，未读真实数据、钥匙串条目、宿主配置或签名私密材料，未安装、联网、调用模型或重复源码测试。GUI/API、安装、macOS15实测及整项目标不由本记录证明。

[固定摘要与私有来源](../../../evidence/phase4/native/build17-artifact-independent-review.json)。
