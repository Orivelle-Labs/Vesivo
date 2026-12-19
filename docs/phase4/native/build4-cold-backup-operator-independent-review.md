# build4 冷备 operator 更正窄审

本审查只读两版 operator、首失败、prepared 和 finish execution 收据；未运行 operator、数据库、SDK 或测试，未读取实际截点、旧 SDK 文件正文、安全项或 Keychain。

原 operator 摘要 `dcaa0df42f2e14529278c783ab79a222c764e5402c2f588985c3f8256f4086c8` 保留。首次完整复制后，文件模式全等检查发现仅 `lark-config/update-state.json` 因子进程 umask077 从 0644 收紧为 0600；首失败收据记录原数据未变、备份保留、没有新增授权或模型调用。

新 finish phase 与原 prepare 使用完全相同的固定 backup 表达式，不复制、重命名、删除、chmod 或替换原备份。它先确认自有进程已退出、旧 Native 摘要正确且 prepared 尚不存在，保存两份完整 inventory，再逐项核对数量、顺序与完整 entry。唯一差异必须为该确切文件、原 kind=file、0644→0600；把备份 entry 的内存 mode 恢复为原值后，整个 entry 必须 deepEqual，且例外数恰好为 1。因此其路径、类型及完整文件 SHA-256 并未被豁免，也没有把真实备份权限改回宽松值。

两边数据库均以 readOnly/query_only 事务截点，整个 databases 对象（版本、表名和行内容）须相同。最初更正只记录库/表计数；审查提出应显式固定 3 库、33 表，主已在 prepare/finish 都补充此断言。最终 operator 摘要为 `57e2c1746cd99af2dbb21983ec63aad5c874d69c019057ad0f7b50c1497b306c`，该补充已关闭，其他严格检查保留。

操作作者随后执行一次 finish，执行收据为 exit0，绑定最终 operator 和私有完整日志摘要；prepared 记录同一保留备份的文件摘要/数据库内容匹配、恰好一次权限收紧、3 库33表、paused=true、agent=false、11200 hold、模型调用历史1。本审查只核对这些既有收据及来源，不把它写成自己重新核验了私有数据库或 SDK 文件。

新增确定阻塞为 0。原 inventory 的范围为路径、类型、文件 SHA-256/0777 权限位及链接目标，不扩称 ACL、xattr 或目录权限的完整镜像证明。本记录也不表示 App4 已安装、登录已完成或真实 Keychain 往返已验证；后续安装仍待新候选封存与相关审查。
