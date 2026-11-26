# Build 14 / candidate-15 独立产物核对

本次对 Root 签封操作、产物及来源绑定进行非作者审查，0 个未关闭实质问题。A 是 Native 实现作者，不以本记录独立验收自己的实现；既有 Native 和新 UI 的交叉源码审查仍归各自原记录。本次不重跑其测试或旧 build 13 的检查。

冻结来源为 `6eb5e7452583183f9c77bd80f6f512d110cafb84`，tree `358179646b69ef2a4074c97048d74f397b441f8b`。实际核对的三个摘要是：

- Native：`2f296556fbc57fd27d8e042daf247fb669e23d6217fbe12979b7808f0b9faa44`
- 内嵌及磁盘 manifest：`72833f273cf9a93c20a4822cd4708e3388ed066e577f422a802efcb9ece6ca2c`
- DMG：`057595bd2af5c0d8b4212a70b3bdea39f2d8dc3f56be7d9949dc5fe2637031fd`

仅一次实际只读挂载。挂载内 App 与封存 App 的 34 文件、16 目录及执行位精确相同；27 资源、18 worker 源与冻结 Git 内容相符。manifest schema 4 / release protocol 2、编译内完整 manifest、原始上游锁与签名后摘要的分离、版本 1.0.0/build 14、arm64、最低系统 15.0 声明、bundle ID 均通过。精确树没有额外数据库、凭据文件或外部 Codex 程序；检查器未发现指定构建路径、Vite origin 或非系统开发库依赖。

Node、CLI、App 和 DMG 的四项原始 strict 验签均通过，实际嵌入叶证书的双 pin、身份及 codeSigning 用途匹配。Node 仅 `allow-jit`，CLI/main 为空 entitlement；DMG 为空 entitlement 且不要求 runtime。卷内说明和 `/Applications` 引导符合清单，Guide `5391220a…70151e4`、Notices `7ee5399b…fd3d7f4` 保持指定摘要。

检查前后新候选摘要不变。`finally` 中唯一 detach 成功，复核本次挂载数为 0；不声称系统其它挂载不存在。首轮检查 exit 0，无实际检查首失败，私有来源均保留于本 worktree 的 `.local/candidate-15-independent-review/`，公开 JSON 只记录相对位置及文件摘要。

Root 的临时签名链清理及清理后验签记录只按封存 artifact 元数据归属 Root；A 未查询 Keychain 清单、默认链、搜索列表或信任。Root 记录 Gatekeeper exit 3 / accepted false，本次未复跑，不算通过；没有 Apple 公证或公开发行声明。未启动 App/SDK/CLI、登录或模型，未读取模型 Keychain、真实数据或签名私密材料，未修改产物或宿主配置。本文不证明 GUI、凭据可读性、真实模型/连接、干净用户、macOS 15 运行或生命周期行为。
