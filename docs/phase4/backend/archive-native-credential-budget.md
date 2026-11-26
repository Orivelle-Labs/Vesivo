# 本地归档与原生凭据桥的等待契约

2026-11-26。基线 `77d313f65b18f83ea7ff98dc6e53a094523bdfed`；实现 `8976e655cee57603fa623ed53717a48f6c8dfe4a`。本增量只改 JS 原生凭据桥的常量引用、归档的两个等待预算及定向合成测试，不改 Native、API/Codex 配置、授权或额度。

## 已确定的问题与未确定的原因

主协调报告：实际本地归档唯一尝试返回 storage，归档未成功，原停止准备仍保留，没有启动新的飞书流程、identity 或模型。B 只审源码，没有读取该实际 profile、数据库、安全项或日志，因此不能确认这次 storage 的唯一原因。

源码存在独立确定的契约缺口：原 `waitForPreparationArchive` 给活动收敛和安全项分类都设 5 秒，但真实 `NativeCredentials.request` 本身允许 get 等待 30 秒。原内存安全项替身即时返回，未覆盖合法的 5–30 秒桥接响应。过早截断能解释一种 storage 路径；本轮没有证据证明实际失败就是这条路径。

原生读取需要当前 attempt、独立存储已接受和 worker 未停止；JS `stop()` 不关闭凭据桥，保留 attempt 和同意。state 事件先于 credential 事件输出。静态审查未发现“取消态或缺少 archive 方法名必然拒绝 get”的源因，但这不排除实际安全存储拒绝、超时或其他 storage 原因。实际首失败必须继续独立保留。

## 最小修复

`NativeCredentials` 导出并复用原有 `NATIVE_CREDENTIAL_TIMEOUT_MS=30000`，没有改变原生桥请求的期限、权限或协议。

归档活动收敛仍限 **5 秒**。仅恢复项分类的外层保护使用该真实桥常量加 **1000 ms** 余量，合计 **31 秒**，给原生桥自己的 30 秒超时先完成处理，同时保留有限外层保护。没有延长其他动作或外部连接流程的 10 分钟范围。

created/unknown 拒绝、已保存配置或私有标记拒绝、expectedRevision、epoch/session/attempt 当前性、取消后的迟到结果防护、事务及安全项保留均未放宽。超时不自动重试、不创建新准备、不删除旧项，也不更新模型预算或 11200 未知冻结。

## 验证与边界

新增测试使用产品的真实 **JS `NativeCredentials` 类**和 Node 受控定时器；Rust supervisor、Vault、账号、网络和 SDK 均为未执行。时间推进是合成时钟，不是实际等待 6/30 秒或真实 Keychain 延迟实测。

- 4 个顶层组，8 个叶子行为：6 秒合法 get 成功；6 秒 created/unknown/missing 仍拒绝；读取期间 revision 或 epoch 变化拒绝；原生 get 30 秒超时且拒绝迟到 reply；活动收敛仍在 5 秒失败。Node 报告包括 3 个分组包装，合计 11/11，通过数不冒充 11 个独特行为。
- 旧的完整业务行、API/Codex 引用及 11200 冻结保留用例只定向运行 1 项，1/1 通过。未重复旧归档或已存配置恢复整套。
- 首轮均无失败。真实 SDK、Vault/Keychain、实际 profile/DB/日志读取、App、HTTP/DNS、模型操作为 0。

命令、源摘要和两份首轮日志在 `evidence/phase4/backend/archive-native-credential-budget.json`。A 的非作者审查另行记录；本作者收据不自行关闭独立审查。这个合成修复不等同真实归档成功，不恢复或追加任何真实重试许可。
