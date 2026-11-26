# build7 取消后冷停 JSON 的独立保持核对

B 非作者仅在 Node 内存读取主协调明确允许的六份既存 JSON：安装后基线、正常退出后快照、修正后的保持比较、两份比较器首失败、导航失败与退出记录。没有打开数据库、实时 profile、Vault、SDK、App 或进程查询，没有读取额外日志或发网络请求。比较器不创建新捕获，也不修改这些源文件。

保存值保持核对未发现确定问题：

- 3 个数据库、33 个表（client 21、native 7、messages 5）。除 `client.requests`、`client.settings` 和 `native.pending_credentials` 外，全部表的行值及数组顺序保持。settings 仅 connection、revision、preparationArchives 改变。
- 旧归档 1 条完整值前缀保留，新添 1 条；字段集合精确，绑定基线中已停止准备的 attempt/session/profile/config/OAuth，stage 为 awaiting_browser、远端结果 unknown，归档时间处于两份快照之间。旧标识只在内存比较，未写入本记录。
- requests 从 48 到 52，旧 48 条全字段保留；新增方法分别为 archive、start、openBrowser、cancel。pending_credentials 从 2 到 3，旧 2 行完整保留，新行对应新的当前准备。这里只证明恢复项索引行保持，不证明 Vault 中安全值逐字节保持。
- 暂停、代理关闭、历史模型 1 回合、政策及调用中的 11200 未知冻结保持；其他预算、账户、任务及历史所在行保持。主协调保存的 summary 与独立计算一致。

可用 schema 标记、各数据库 userVersion、表集合及已有行的列形状一致。快照不含原始 DDL、索引或触发器，不能据此宣称已独立比较全部原始 schema。

两处首失败仍有明确来源：第一份记录的断言提及 null-prototype，报告的 native.active_model 值在基线及结果快照均未改变，符合 SQLite 返回对象与 JSON 普通对象比较的问题；保存后的 JSON 本身不保留原型差异。第二份记录明确指出遗漏 preparationArchives 预期键。修正报告绑定相同的已保存快照摘要，并声明仅解析既存 JSON、没有重读实时数据库。B 核对了这些记录与数据的一致性，没有重演或亲验主协调最初执行。

导航标题、正常退出后自有进程为 0、本人未输入及新增实际操作为 0，均来自主协调记录，不是 B 的现场观察。App 退出码仍为 null，不能把 OS 查询成功或进程数 0 写成 App exit0。实际被拒目标仍未知，数据保持结论不关闭登录故障、真实模型或完整升级验收。

审阅有一次输出偏差：首个结构探查把一个私有数据库键名摘要带入工具输出，没有输出数据行或安全值。随后仅使用固定 client/native/messages 别名；该标识没有进入公开记录，也没有据其生成公开字段。不声称所有工具输出从未出现标识。精确六份输入摘要、比较范围及角色归属见 `evidence/phase4/backend/build7-preservation-independent.json`。
