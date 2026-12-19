# Downloads 目录纠正独立窄审

2026-11-25，A；只读审查主固定 `2684a48` 相对 develop `3a619` 的五文件差异，0 未关闭阻塞。本次是目录拼写与已审计划恢复的源审，不是材料或实际签名验收。

默认路径改为操作系统提供的 `userInfo().homedir/Downloads`，仍要求绝对路径、真实 owner 目录、直属 `Vesivo-Signing-*`、owner/700，并拒绝链接和 broken link。既有路径用例同步纠正，未删除原负例。主报告该用例 1/1 通过；A 未重复执行或读取 Downloads。材料由本人自行迁移、主复核原身份/两 pin/权限及旧位置不存在，仅引用其公开执行记录。

`self-signed-keychain.mjs`、`integrity.mjs`、公开 pin 和原生代码相对基线均未变。显式许可 guard、唯一项目临时 Keychain、可能登记搜索列表、保留默认链/信任设置、仅清理自身链并核对清理结果，以及先探针后候选、首失败保留的边界保持。计划顶部按本人“现在可以继续推进”恢复此前具体签名范围，不扩展安装、真实服务或 6/7/8。

A 未读私钥/P12/密码或 Downloads，没有 Keychain、签名、App 启动、挂载、网络操作。实际 CMS/最终产物需在主执行后另作非作者核验；此源审不能证明运行、系统信任或分发就绪。固定源码摘要与未变断言见[窄审收据](../../../evidence/phase4/native/independent-downloads-path.json)。
