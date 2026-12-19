# build21 候选状态

后续安装状态见[build21 安装及重新关注检查点](build21-installed-api-checkpoint.md)：已安装并正常退出；下文「尚未安装」等表述保留封存时历史截点，不代表后续当前状态。

2026-11-27。**自签名 App/DMG 已封存并完成独立静态包装复核，尚未安装、启动或验证真实 GUI。** 安装版本仍为 build20，其最后封存的全局暂停、代理关闭、排队任务及已过期测试范围待本人解锁后收尾。

build21 修复过期会话许可无法暂停／撤销的问题。例外仅限当前账号及会话已有的同值合法过期时间，并要求拒绝或撤销、权限单调收窄。正常授权、身份、CAS、正常暂停／恢复及用量／未知冻结保护保持，界面结构未改。新增3个隔离回归及1个必要旧目标分别通过，真正产品失败及更早 fixture 错误均保留；这不是实际 GUI 撤销通过。

冻结来源为 `fba892bd43ae7f09fee5f1249af45ad1e2ab1c86`，树为 `61179e4f3f1370dec27b0eca72d4df882ae01891`。产物位于本工作树 `.local/phase4-self-signed/candidate-22/`：

|产物|SHA-256|
|---|---|
|Vesivo-1.0.0-build21-arm64-self-signed.dmg|`a6214311291eaee959e786b288b927d5c82985dcefa09f0aaadc37b478b5baa6`|
|Native|`455b6dfaea93220f4cca2274c2410f070183fcb8b04ac5a109465667ed74517f`|
|资源 manifest|`658bb5ad57bd9ef59f16d0f607b8d7c3cb49f0accc683bf3a2d508ea555da70b`|

生产31步完成，签名 Node/V8/SQLite、随包 CLI 版本、最终只读 DMG 字节比对及卸载、临时签名钥匙串回收后严格验证通过。非作者核对34文件、16目录、27资源、18份 worker 源和四项严格签名，0项未关闭问题。默认工具沙箱的首轮信任错误单独保留；同一产物在工具沙箱外通过，未重签。Apple 公证未执行，Gatekeeper 退出3保持其真实含义。

源码修复、构建和静态复核新增 Native 启动0、真实飞书／模型调用0；构建专用 CLI 版本进程累计21。保守模型尝试仍为12/18，已报2,627与未知冻结112,004分开，停止阈值131,072不变。本人已批准同一 API 范围内未达18次无需重复申请模型额度；本记录不发出新调用。

原生 API 真实工具闭环、Codex、干净用户首次安装连接、代表性0.3凭据升级及完整生命周期／真实睡眠仍未完成。没有 main 收口、上传或公开发布。机器记录见[候选](../../evidence/phase4/build21-candidate.json)、[独立静态复核](../../evidence/phase4/native/build21-independent-static.json)及[源码修复](expired-permission-revocation-source-status.md)。
