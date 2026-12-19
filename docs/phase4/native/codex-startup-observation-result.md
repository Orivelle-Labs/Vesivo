# Codex 诊断在代码身份核对处停止

2026-11-30。本人明确允许本次辅助程序保留正常 HOME，Codex 子环境继续独立。冻结的原生诊断程序实际运行一次，11,201 ms 后保存结果并退出；固定 SDK 的文件摘要不等于历史预期，返回 `sdk_file_binding_changed`。程序 exit 0 只说明失败收据保存成功，不表示 SDK 成功运行。

源码顺序和保存结果一致：摘要比较在管理检查之前。实际新增文件核对 1 次，SDK 子进程、管理元数据／forced 布尔、日志、登录／OAuth、钥匙串、飞书、模型和业务写入均 0；没有创建 owned profile、执行绑定或 SDK PID，不能查询系统日志。辅助程序没有执行修改本机配置的步骤；没有对本机配置做前后全文比较，也不声称框架内部 I/O 已被仪表化。

只读文件核对已消耗，逻辑 Codex 准备累计 9→10；本次父 HOME 单次调用例外也已使用。当前实际摘要和版本未保存，变更原因未知；原历史预期 `3b6d00deea5fabc50ad34be1872b8e4ead1638d23c68fabb7837edc07f0cf1e0` 保持，不能用失败结果自填新预期。原方案的文件变化停止条件生效，不重跑 producer、不替换程序或追加日志。

见[实际结果及私有收据摘要](../../../evidence/phase4/codex-startup-observation-result.json)。保存执行与公开映射的有限非作者复核均为 0 open，分别见[执行材料复核](../../../evidence/phase4/codex-startup-observation-result-review.json)、[公开映射复核](../../../evidence/phase4/codex-startup-observation-public-review.json)；实际进程／退出事实仍归 Root，复核没有再次读取安装 SDK。

下一可审阅范围仅是[一次当前代码身份只读核对](codex-current-code-identity-plan.md)，不包含 SDK 执行。已通过的 build23 API、菜单恢复及所有旧用量保持；最后实际 SDK 启动仍是 build11 的 `managed_preferences_sync`，其平台原因尚未观测，真实 Codex 工具闭环和完整首发均未完成。

该只读工具的[准备与限制](../../../evidence/phase4/codex-code-identity-preparation.json)已固定，4 个唯一合成目标通过，非作者源审 0 open；尚未创建新批准或执行检查。两次原合成夹具用了系统临时目录并按原 finally 路径清理，测试继承环境未清空，不能把作者原 hostChanges 0 解读为临时文件写入 0 或 OS 级 I/O 已观测；Root 已说明约束失误。后续检查仅使用清空环境和项目内私有临时目录。
