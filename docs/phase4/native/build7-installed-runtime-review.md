# build7 安装后运行限定独立审阅

本轮限定审阅为 0 项实质问题。新 fix 分支以 develop `4722f266f066c4b5f43c1b351de2a9cf685187c8` 为基础，仅新增此文与对应 JSON，不合并产品变更，不改原 build6 审 `9a4bb8f`。A 只读 Root 指定十份既存 JSON，没有运行 App/PS/SDK/网络/测试/operator，也未打开实时 profile、数据库、Vault、其它私有文件或日志。

安装收据引用源 `65e52fa27849c5a41f868d0679c17e2810169f53`、tree `6c9a5ec5349b805c956398011ad7483273aec087`，Native `bd0f812afd7b60f97ae2fe5735040d0df052853cce325ccead8e1b52574c4ea4`。这些引用与启动、staging release/manifest/Native 记录一致；prepared 实际摘要被 install coldBackup 引用，before 摘要同时匹配 prepared 与 comparison。staging 的签名、27资源/34文件及冷备完整性仍是 Root 收据结果，A 未重新验签、读取产物或重开备份库存。

A 在内存独立比较前后 3 库33表及 schema/table 集合：32 表完整相同，唯一差异为 settings/revision，安全整数且非递减；其它设置、connection、requests 和全部 native 表精确保留。独立 after 摘要为暂停、代理关、未知冻结11200、历史模型1、任务1，与 prepared/comparison 一致。没有输出原始行、账号标识或配置值，33表仅保留规范化摘要。

记录中的原 Native/worker 与 Root 引用一致，spawn、父进程和独立组关联一致。Cmd-W 后原进程保留，但窗口 inventory 不可用、数量 null，AX 可取 HTML，二者不能证明隐藏或可见。第二次同环境调用退出码0、无 signal，仍是原 Native/worker 各1；随后 Root 实际截图看到窗口。

Root GUI 记录版本1.0.0/build7、API配置引用/keyConfigured 元数据、旧取消任务1/记忆1、暂停及代理关。Cmd-Q 即时 CUA inventory 尚显示运行，随后 OS 收据自有进程0；没有退出后 AX 读取。原 PID/worker/组关联及这些 GUI/OS 事实均归 Root 现场，A 只核结构与来源，不将其冒充独立现场观察。

已结束区间新增授权、身份、模型、外部业务写入均为0；这不是未来流程结论。密钥值/Keychain往返、完整升级、完整lifecycle、专用菜单、睡眠/唤醒、干净用户或真实模型/API仍不由此证明。十份输入、安装引用、规范化表摘要和观察边界见 `evidence/phase4/native/build7-installed-runtime-review.json`。
