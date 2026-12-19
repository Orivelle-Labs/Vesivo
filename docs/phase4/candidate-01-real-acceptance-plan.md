# candidate-01：安装与第6、7、8项的具体范围

2026-11-25。自签名封装及非作者静态检查已完成；本文件列下一步项目外安装、测试Keychain和真实账号操作的具体范围，待本人按原任务要求批准。未据签名包成功宣称GUI首次使用或真实模型通过。

## 固定产物

- 1.0.0/build2，arm64，最低15.0仅声明。源提交 `3fa33828f3efb61310f70201c153e1253a5c94e5`。
- 候选在本工作树 `.local/phase4-self-signed/candidate-01/`：`Vesivo.app`、`Vesivo-1.0.0-build2-arm64-self-signed.dmg`。
- Native SHA256：`f32f83ead113cb1d8f6cfecee327b4599a517e78fa1b3e855fcc8eb391573ed9`。
- Manifest SHA256：`75c4062fa8c1745afb4693fdc39fe24e226f73b5c5bcea6db1a8d4556e7de9b4`。
- DMG SHA256：`6e7851fce76b45fe994a02c80667d043b8c24a335f4e46e10f9b7e36d7238d64`。

App/Node/CLI/DMG严格签名及最终容器字节均通过；临时签名Keychain已清理，清理后原严格验签仍通过。未Apple公证，Gatekeeper只读评估拒绝（exit3），需要时由本人仅对该应用批准，不关闭保护或改系统信任。

## 安装和隔离数据

安装目标为 `/Applications/Vesivo.app`，最近只读检查不存在；执行前再检查，若出现无关现有应用则停止。先安装保留原0.3.0的副本，再从固定DMG覆盖为本候选。原0.3.0原包不动，native SHA仍为 `a1514a32829e0e0704e2dcbaa671439ad93178e9fac008c4337086bd1713ba0e`。不安装依赖、更新系统工具或更改默认配置。

只启动以下两个项目内规范数据目录，使用逐进程 `VESIVO_DATA_DIR`，不改HOME/CODEX_HOME/launchctl或默认生产库；常规macOS/WebView缓存属于此次应用运行影响：

|用途|目录（相对本工作树）|应用专用Keychain service|
|---|---|---|
|合成升级|`.local/self-signed-upgrade/upgrade-20261125/data`|`app.vesivo.client.9642ff33a9f9296aa6207f58`|
|真实API/Codex|`.local/phase4-acceptance/api-codex-data`|`app.vesivo.client.7f1503b55906d8c01103b6cd`|

不导出已有密钥或复制登录token。系统凭据弹窗、官方网页和组织批准由本人处理。两个测试profile不自动导入默认Application Support；原70180历史用量/63418未知冻结不读、不改。

## 8：先验证实际升级及原生运行

合成种子已准备，保持暂停、代理关闭及虚构飞书身份未恢复。仅在上述升级service创建一个新的合成测试凭据，旧版/新版各一次精确localhost固定请求，共2次；不联系真实模型。旧版固定测试成功并退出后，仅fixture helper一次性恢复合成Codex needs_check，形成非活动API基线；然后备份/快照、替换安装App、同目录启动并退出、严格逐表比较。许可、任务/墓碑、UUID/游标、accepted/verified/unknown及合成已用7080/未知冻结6341均保留，不把合成Codex配置说成真实登录。

在合成profile验证单实例、关窗常驻、菜单恢复、暂停和正常退出/自有进程收敛。允许本人正常睡眠/唤醒一次的无活动检查，保持全局暂停/代理关闭；不改pmset或阻止睡眠。带活动模型睡眠不含在本轮4回合内，若仍需覆盖另列具体最小新额度。

升级比较完成并保留备份后，可在这个纯合成profile验证移除/重装App的数据保留和GUI彻底清除测试数据/本service测试凭据的语义，随后保留最终候选安装；不清除真实API profile，不注销/撤销飞书或Codex共享登录。

## 6、7：一次受控飞书准备与两种真实模型

使用本人指定会话中的受控群别名 `controlled-group-01`；真实名称仅用于本轮GUI定位。私聊备用不额外读取。最多一次首次连接attempt（10分钟或其自身过期/取消即停），本人处理官方确认；最多4次逻辑本人核对（首次1、发现前1、窗口前1、一次重启恢复1）、发现一页前50个群、最近已开始分钟的一窗baseline（最多1消息/1分页调用），不翻页、不重试或另建grant。逻辑核对含官方auth status/user_info；注册、OAuth轮询、组件内部续期不等于4次总HTTP。

首次OAuth固定请求：`im:chat:read`、`im:message`、`im:message.p2p_msg:get_as_user`、`im:message.group_msg:get_as_user`，官方CLI自动补 `offline_access`。`im:message`官方名称包含获取和发送，不能称严格只读授权；本轮不添加独立工具能力，不申请 `im:message.send_as_user`、文档或日历权限。注册模板的网页实际列项须本人核对，多出权限时停止，不代批准或补权。

代理先关闭，只执行唯一baseline并确认用量1/1、activeReads=0，再暂停并配置模型策略。耗尽同一读取grant后，用owner_gui任务和本机合成记忆测试，不再读取飞书：

|项目|本轮上限|
|---|---|
|API|`https://us-la-2.node.orivelle.powerbyte.io/v1` / `gpt-6.1-luna`，最多2次生产模型回合、1次本机工具；密钥由本人GUI输入|
|API保存恢复|保存后完全退出并重启一次，用原生Keychain同一密钥走生产路径；不额外固定连通测试|
|Codex准备|最多一次支持安装检测及一次既有登录/模型/主体/指令来源核对保存；GUI实际信息由本人核对，若不兼容就停；不改其配置/复制token|
|Codex推理|兼容且本人已核对后最多新增2次生产回合、1次本机工具，planner固定low|
|累计预算|模型4回合、工具2次，单任务2回合、外部写入0、跟进0、单任务120秒；累计token停止阈值32768，不是金额或单轮硬限|

预期工具为一次 `memory_search`，下一模型回合必须收到对应toolCallId的真实本机结果。完整工具目录仍存在，提示词不是硬只读白名单；外部动作不授予、maxWrites=0，本机工具若偏离搜索即记录失败并停，不加额度。API任务先本人GUI确认完成或取消保留冻结，再切Codex重审同一策略，将累计模型上限2→4、工具1→2，已用/冻结不重置。缺usage、unknown、失败、超时或阈值不足均保留原结果，不自动重试/退款/切计费方式。结束全局暂停、关闭代理、完全退出。

## 仍须分别说明

本机隔离profile不替代真实干净macOS用户，既有本人账号也不冒充此前未配置Vesivo的新用户。当前安装来源为本机产物，不冒充真实浏览器下载/隔离来源。macOS15实测已按本人决定移除，其他未豁免条件、最终审查和main收口继续按矩阵保留。公开上传、push/tag/Release未包含在本次范围。
