# build15 单次本机读取公开映射复核

本审只核 Root 固定 `c3a0a2e7b9e61b0a48d9eb66de0767cbf7a3e863` 的新公开映射，及随后 `088b1ce63a040d3babf81fa2007fea8f8120e83c` 的一行修正。C 是既有 UI 作者，本次作为 Root 新记录的非作者核对来源、计数、历史与当前边界，不审自己的 UI，也不接受尚在进行的 Native 修复。公开映射当前无未关闭实质问题；产品本身仍有 **1 项实现阻塞**，engineering / independent_review 保持 failed，整体验收未完成。

发现并关闭 `C-PUB-15-01`：原矩阵 `installedLocalContext.credentialReadStatus` 留有安装时的 `not_run`，与本次已消费检查不符。Root 在 `088b1ce` 仅将当前值改为 `unconfirmed_stopped`；历史矩阵的 `not_run`、原安装八份收据及计划 `63cf4644…85fa` 原字节保持。

Root 结果与 B 保存执行审一致：本人明确批准的 1 次启动、1 次 GUI 核对返回固定 unconfirmed/stopped，Stop、模型、工具、服务与业务写入新增均0。4.546秒是点击/AX工具耗时，152552毫秒是启动至冷备区间，不是 Native/Security 调用耗时。正常 CmdQ 后精确自有组0，未取得 App 自身退出码、未查退出后AX。30个非settings表不变，Native failed 与 worker complete 各新增1条且ID对应、旧审计行保留；5次模型、57833未知冻结、6取消任务及9撤销许可保持。冷备79项/6处权限收紧/2链接不跟随仅归 Root 保存记录与 B 审阅，不是 C 重做。

逻辑凭据阶段6→7不代表一次实际 OS 取钥；是否进入、返回或出现系统提示均未知，也未确认可读。自身审计 snapshot 触发取消的源码结论归 A/Root，本审不将其作为实际阶段轨迹或旧 build13 API 超时根因。许可已消费并关闭，不退款、不重试；API13、Codex11、expiry偏差和原首发缺口保留。

核对6份主公开输入，9个直接公开摘要引用、7个获准 Root metadata 摘要，以及历史矩阵/原八份安装收据的字节保留。未跟随 before/after、原账本、库存、认证或备份数据；没有测试、gate、签名、挂载、系统、GUI、SDK、网络或钥匙串操作。Root 自身50引用及非gate检查不冒称 C 重跑。精确输入摘要和已关闭意见见[收据](../../../evidence/phase4/ui/build15-local-read-public-review.json)。
