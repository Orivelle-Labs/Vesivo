# Build13 / candidate-14 独立静态产物审阅

本次限定检查0实质问题。A不是Root签封操作及脚本作者；独立source范围仅Root打包/校验工具和冻结文件绑定。A是Native实现作者，不在此独立审自己的实现；Native增量由B `d8c3487`另审。来源固定 `a3a5414f6eea7b91171b1ff335f480d89d5db18b` / tree `55c43912c9e22a8012379394776b1391a732b140`。

只对新DMG实际readonly attach一次，无App/SDK/登录执行。卷内App与封存源34文件、16目录全同，27资源及18worker源与冻结Git内容相符；原始上游lock与私人签名后摘要保持分离，磁盘/Native编译内manifest一致。版本1.0.0 build13、arm64、最低系统声明15.0、原appid及签名双pin相符。Node/CLI/main与DMG共4项原strict验证均通过；Node仅allow-jit，CLI/main为空。Guide/Notices及卷内文本摘要、Applications链接一致，无额外工作库/凭据/外部Codex程序，私有构建路径及Vite来源标记未见。

三摘要：Native `2998cdcb6f6079f04c51297aa102e6261629d78b096c9a7e5d93eb4c689a4209`；manifest `1c33ce0aab986b5ae4d21f1ce2d74bae51354d4f8284ed7c29c8a3f14fa1c5ca`；DMG `0c712127509dfcdd78707b7e8fd145f79330de5780f1533e310fcfff1fe6a1a2`。结束finally detach退出0，本次owned mount观察为0；不声称其它系统挂载归零。私有本次操作器/结果/cleanup摘要见JSON，原结果不覆盖；检查器未执行草稿也保留。

Root临时签名链cleanup及其后strict只按允许的artifact/state元数据归属，A未查询任何Keychain清单或值；本次实际签名验证仍采用普通macOS权限和原leaf requirement，未改trust/default/search list。未重跑Gatekeeper，既存exit3/accepted=false不提升为通过；未公证、未公开发布。无源测试、runtime smoke、安装或真实服务操作，也不据此证明GUI、凭据往返、macOS15实测或完整生命周期。
