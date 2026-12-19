# Build 14 安装及无活动窗口：保存材料独立复核

以 Root 保存材料截点 `b869bece929dd6a30164dd8e40713cfd830be938` 为基线，限定审阅16份白名单JSON、7份私有算子及公开本地升级计划，0个未关闭实质问题。A不是这些Root算子的作者；A是Native实现作者，本记录不独立验收自己的实现，也不重复候选产物验签或旧测试。

来源绑定与此前candidate-15独立产物记录一致：冻结源 `6eb5e7452583183f9c77bd80f6f512d110cafb84`、tree `358179646b69ef2a4074c97048d74f397b441f8b`；Native `2f296556fbc57fd27d8e042daf247fb669e23d6217fbe12979b7808f0b9faa44`、manifest `72833f273cf9a93c20a4822cd4708e3388ed066e577f422a802efcb9ece6ca2c`、DMG `057595bd2af5c0d8b4212a70b3bdea39f2d8dc3f56be7d9949dc5fe2637031fd`。保存的安装绑定、旧13 Native pin、算子摘要、B技术预检与独立产物收据相符。算子采用唯一stage、同文件系统原子保留旧App；回滚只限stage替换失败，后续清理失败不冒称已回滚。Root的挂载清理收据记录detach成功、已卸载，本次A不查询OS。

A仅在内存比较既存before/after：3库33表，32张全表逐行精确，含Native全部7表；userVersion及表集合相同。settings只允许连接身份 `verified→unverified`、与算子一致的固定提示及revision非递减，其余连接字段和设置值精确。5条模型调用、57833未知冻结、6项取消任务、全部策略停用撤销、9项许可撤销及受控群暂停均保持。没有输出数据库行、账号绑定或私有键后缀。保存行不能证明DDL、索引、触发器或凭据往返。

GUI和进程事实均归Root：About14、暂停/代理关闭、6取消任务、记忆1；原Native/worker各1且父进程/进程组关联一致。副实例exit0（154 ms）及同binary恢复exit0（134 ms）后仍是原进程。CmdW的AX结果为无窗口可用，另有原进程驻留记录；窗口恢复来自Root GUI观察，不等同实际tray点击。正常Q后Root范围内进程0，主App退出码未知，无post-Q AX；实际tray、sleep/wake未测。

79项新冷备、6项权限收紧、2个固定vendor链接不跟随、字节一致和源未变仅核算子逻辑及Root保存result；A未读取冷备树或库存，也未重开备份库。正确prepare一次归属Root提供的执行历史；保留的首生成器错误是旧build12注释守卫在installer/launcher创建前拒绝，执行前修正，不是产品运行失败。

审阅者自己的首次汇总把不同前缀的差异标签直接比较而报错；此前全表断言已通过，随后仅核标签与原算子、两份摘要及保存比较完全一致，未重复全表比较或改动Root材料。该首错误按审阅过程保留，不混为产品失败。私有审阅结果位于本worktree `.local/build14-installed-runtime-review/`，公开JSON只保留相对位置、摘要、规范化差异及布尔/计数。

A未执行算子、App、OS查询、GUI、SDK、网络、签名、Keychain/CFPrefs或测试，未读取live DB、认证正文或冷备库存。Root本次新增连接恢复、身份、模型、工具及业务写入均按保存范围为0。本记录仅关闭本地安装/无活动窗口保存材料的一致性，不证明完整生命周期、凭据升级、首次用户、真实模型/授权、最低系统或公开分发，也不新增实测额度。
