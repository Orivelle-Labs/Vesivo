# build3 安装、迁移和退出操作收据窄审

本次是非操作作者对已有源码、结构化截点和操作收据的只读复核，不是重新操作 App 或执行比较器。实际产物仍绑定 build3 的 Native `678ee7da1afb8c203d0b98607dfd201c8e671b20117235c6b86d2b5a67500961`、manifest `e7338ea5e6b5e25c3fcae2b60fa10d38afa12773a18875dccb7575741d8cc535`、DMG `4bf5352877b0b85be48b29584c6dc1360f054f3cddcc93c523a681bab0347d0b`。编译源为 `b87995868f50dfcf37f683c206fab62265d7546d`。

对 before/after JSON 只在内存计算表级 canonical 行摘要及结构，不输出记录、账号标识、配置值或正文。三个数据库均为 33 表，版本及表名集合相同；29 表全部行结构不变，实际仅 client 的 settings、permissions、grants、agent_policies 四表变化，与比较收据列出的集合一致。逻辑实例与账号绑定、原连接历史、任务/模型调用计数及 11200 unknown hold 保留。新状态要求独立重连，暂停且代理关闭，没有继承旧准备或读取同意。

首个 operator 错将迁移后状态期待为 owned。冻结产品源码和既有严格比较器明确要求旧共享连接变为 reconnect-required。两版 operator 的所有原 assert 行均保留，唯一修改原断言是纠正该枚举；修正版另外增加既有 `compareIndependentUpgradeSnapshots` 调用，并有读取既存 after 的 compare-captured 分支。prepared、comparison 与首失败收据中的 before/after 摘要完全一致；首失败的 script 摘要也匹配保存的原 operator。没有证据表明通过重新启动、重迁移、改库或删断言换取结果。

复用的严格比较器先精确验证连接及撤销变换，再把允许变化归一回旧状态，交原全库表联合比较；新表、遗漏表及其他行变化仍会失败。实际 agent_settings 未变化，手工旧 allowlist 中该表的存在没有被拿来掩盖第五项变更。该适配器只包装已捕获数据库结构，没有真实 Keychain 读取材料；其严格结果不能证明凭据可访问。

操作作者的收据记录同一已安装 Native + 随包 Node 各 1，关闭窗口后 Native 常驻，显式请求第二实例仍仅 1+1 且原进程保留；从 GUI 正常退出后自有 Native/随包进程均为 0，operator 发信号为 0。实际安装、启动、GUI 和退出观察归属于操作作者；本复核只核对现有收据及其绑定，没有重新观察桌面或查询活动进程。

未发现本窄范围内新增确定阻塞。API 保存引用和 GUI `keyConfigured` 只是配置/元数据，未在升级后实际读取 API 密钥或完成 Keychain 往返，因此本记录不将整体 upgrade 标为 passed。也不扩为活跃 Codex 回收、真实服务、首次用户或 sleep/wake 验收。

本复核未打开数据库、未执行 root/B 比较器或新测试，未启动 App/SDK/登录/模型，未读取宿主配置或 Keychain，未修改被审收据。公开 JSON 只保存表结构、计数、布尔结论和文件摘要。
