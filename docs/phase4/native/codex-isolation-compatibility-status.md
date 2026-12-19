# Codex 隔离启动兼容调查

2026-11-30 增量：已[准备准确启动归属和日志脱敏工具](codex-startup-observation-status.md)，离线编译／纯检查及有限交叉审查完成，实际 SDK 或平台观测仍未发起。本页下面保留 11 月 28 日源码调查截点，其未准备探针的描述属于该截点；具体平台原因仍未知。

2026-11-28。本轮只检查已经缓存的官方固定源码与 Vesivo 配置构造，未运行 Codex、读取本机偏好或增加登录／模型次数。历史 build11 的失败阶段仍是 `managed_preferences_sync`，具体 macOS 拒绝操作或平台原因尚未观测。

锁定来源为 OpenAI Codex `581161ab41e643d942e1e1b5f561034060bf18e3`。B 核对6份缓存文件与该树的 Git blob，Root 复核适用启动入口、管理要求加载及 Native guard 的关键位置和来源摘要：

- 两个适用的 app-server 公开启动入口使用默认 `LoaderOverrides`。选择用户 profile 或测试用户配置只改变用户配置层，不能跳过管理同步。
- 内部忽略管理要求或传入空的管理要求覆盖会丢失约束，也不是当前 CLI 暴露的可保留策略的修复入口。
- Vesivo 已显式设置独立 `HOME`、`CFFIXED_USER_HOME` 和 `CODEX_HOME`。当前问题不能归结为漏设这些路径。
- Native guard 只检查管理状态布尔值，不同步或读取偏好正文；该布尔值没有独立传输错误状态，不能替代官方同步成功，也不能据此吞掉启动失败。

因此不修改外部程序、不制造空管理策略、不放宽偏好服务访问，也不重复发起登录作为修复。下一项最少事实是：相同隔离环境下，具体哪个平台操作导致同步失败。合成域观测也必须先界定缓存写回与 IPC 的隔离，不能假定设置 `HOME` 就约束了系统偏好服务。本轮没有准备或执行该观测。

这项调查排除了在已审入口上使用用户配置开关绕过同步的方案，没有证明历史失败一定由 Seatbelt 拒绝导致，也没有建立 Codex 真实验收通过。来源和范围见[机器记录](../../../evidence/phase4/codex-isolation-compatibility-source.json)，历史实测见[build11 原件投影](../../../evidence/phase4/build11-codex-managed-sync-failure.json)。
