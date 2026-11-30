# 本次诊断父进程 HOME 条件的单项确认

2026-11-30。本人已批准[启动诊断方案](codex-startup-observation-plan.md)，原方案 SHA-256 为 `7b290c576e6980c0cc51f9aab2bcabd32e0b4bc54c322d30697e0085a9884512`。两次自动审批均在 CreateProcess 前拒绝，实际检测、SDK 启动、管理检查及日志读取均未发生。本文件只提出该拒绝涉及的父进程环境条件，不增加检测／启动／日志／调用额度，也不重开旧流程。

拟请求本人明确的唯一例外：允许本次项目内原生诊断父程序保留本机 `HOME` 环境变量，执行原已批准的固定 `/etc` 元数据及两个 `CFPreferencesAppValueIsForced` 布尔检查。父进程不设置 `CFFIXED_USER_HOME`；其余继承环境清空，只给固定系统 PATH、locale 和项目内私有 TMPDIR。父程序除批准记录、自身、固定 SDK 代码及项目内新输出外，没有显式按 HOME 读取配置的源码路径；不调用偏好值／同步 API，不打开宿主 Codex 配置、认证、全局指令或钥匙串。

Codex 子进程没有此例外。冻结的 producer `a001b579bda16b371f7f48628e1e7d9b959eb07e66a1f2be3a0d41dae34024f1` 在创建子进程命令时先 `env_clear()`，再设置项目内独立 HOME、CFFIXED_USER_HOME、CODEX_HOME、XDG 和 TMPDIR；继续使用原生产沙箱与启动参数。纯命令构造检查及独立源审已核对这一点，没有因此启动 SDK。本次仍不复用本机 Codex 登录或任何配置正文。

不直接改成父进程独立 HOME 的原因是管理检查必须继续识别设备／用户既有强制要求。Apple 的[布尔 API 文档](https://developer.apple.com/documentation/corefoundation/cfpreferencesappvalueisforced(_:_:))说明该接口的用途，却没有承诺重定位 HOME 后的管理状态等价；所查[公开 CF 路径实现](https://github.com/apple-oss-distributions/CF/blob/main/CFPlatform.c)也不构成本机框架的等价证明。框架内部 I/O 没有仪表化，不能保证其内部绝不访问持久偏好。若本人要求连管理状态检查的父进程也必须使用独立 HOME，则当前工具停止执行，不以隐藏管理状态或较宽沙箱替代。

确认后仍先提交自动审批；不是绕过其拒绝。若获准，沿用原文件检测 1 次、启动尝试 1 次／30 秒、退出并收敛后精确日志查询最多 1 次／5 秒／1 MiB 的限制，登录／OAuth／模型／工具／飞书／外部业务写入均 0。没有追加应用安装、产品修改、系统配置或外部程序改写。该诊断不等同于产品 Codex 工具闭环通过。
