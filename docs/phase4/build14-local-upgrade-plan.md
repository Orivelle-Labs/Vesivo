# build14 本地安装与无活动验证

沿用本人此前明确批准“先安装并验证升级”的同一安装升级范围，继续必要的后继修复版本；不重开已结束的build13真实测试。对象仍为`/Applications/Vesivo.app`及原项目专用数据环境，证书、bundle ID和数据归属不变。此步骤不增加账号、身份、消息、模型或凭据实测额度。

候选为1.0.0/build14、arm64，冻结源`6eb5e7452583183f9c77bd80f6f512d110cafb84`，tree`358179646b69ef2a4074c97048d74f397b441f8b`。DMG `.local/phase4-self-signed/candidate-15/Vesivo-1.0.0-build14-arm64-self-signed.dmg`，SHA256 `057595bd2af5c0d8b4212a70b3bdea39f2d8dc3f56be7d9949dc5fe2637031fd`；Native `2f296556fbc57fd27d8e042daf247fb669e23d6217fbe12979b7808f0b9faa44`，manifest `72833f273cf9a93c20a4822cd4708e3388ed066e577f422a802efcb9ece6ca2c`，artifact.json `f25ce43f19be5b88fa64b159e5f16d53a740fd12d1491044a4c8df7722be33c5`。A只核Root新产物，4strict及完整清单通过，一次只读挂载已卸载；UI源码由B非作者核C修复。未公证，Gatekeeper仍拒绝，未改信任或隔离。

先核本轮自有进程已停、旧13 Native为`2998cdcb6f6079f04c51297aa102e6261629d78b096c9a7e5d93eb4c689a4209`，原数据与已关闭13实测的完整冷备及最后快照一致：模型5、冻结57833、6任务取消、策略与9许可撤销、群暂停、paused/off。任一漂移即停，不改账本或旧数据来凑一致。复用该完整冷备，不重新打开备份库。

B先有限核对最终绑定及算子。新App从最终DMG只读挂载复制到Applications内唯一暂存路径，严格核对后，原13 App原子保留至`.local/phase4-acceptance/owned-build14-upgrade/installed-build13.app`，再替换目标；临时挂载finally卸载。不删quarantine，不启动旧App读取新库。

受控启动仍显式指向原专用数据目录，普通Native环境、子程序使用既有owned profiles。只核About14、全局暂停/代理关闭、6取消任务与本机记忆；新副实例应exit0且原Native/worker各1，CmdW驻留，再用同二进制恢复窗口，最后正常Q并按本次PID/进程组/安装路径核自有0。实际菜单栏与物理睡眠继续待本人方便，不将二进制恢复当托盘点击。遇登录、钥匙串、授权或其它意外要求，停止并交本人，不新发连接或保存密钥。

不点击连接、模型保存/测试、启用代理、继续活动、会话许可或读取。本次新增恢复/OAuth/身份/窗口/模型/工具/外部写入均0；不归档或重建已有profile。后端requireIdentity阻止未恢复身份时保存关注设置，故本次不尝试用真实账号验期限表单；6个组件离线用例不能提升为该现场通过。

退出后只读比较3库33表：允许既有启动的identity verified→unverified、固定恢复提示与revision非递减，其余表/设置、Native配置、历史账本、57833冻结及全撤销保持。保存新完整冷备、收紧权限且仅保留既有2个固定链接不跟随。比较与库存包含自有不透明认证字节，不作密钥回读。新故障保留原件并停，不追加实际调用。

本地结果只证明14安装、无活动窗口子项和数据保持；API最后实际仍是13失败，Codex最后11失败，首次用户、干净分发、完整凭据升级、无SDK环境及真实菜单/睡眠均保留缺口，不授权main、push/tag、上传或公开发布。
