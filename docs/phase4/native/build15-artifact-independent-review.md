# Build 15 / candidate-16 独立产物核对

本次对Root构建、签封产物及来源绑定作有限非作者审查，0个未关闭实质问题。A是Native实现作者，不以本记录独立验收自己的实现；B的独立源码审查与Root集成另有归属。本次没有重复源码测试、旧候选检查或构建阶段smoke。

冻结源 `2e32847330581bd42d6d8e3eda9da1e0ad8ae539`、Git tree `9ec00b5645df365e9038868ba048fe50d849e6b2` 与本次artifact及Root构建完成收据一致。实际绑定摘要：

- Native：`5b81e5d35a54fa6c902810086ad921200c02024e4c447f50879aa35d04bcb595`
- 内嵌及磁盘manifest：`44a8415548ec8218cb5869335b08b602c746913ad1f56e6adf03a94fcbf7ff73`
- DMG：`02e282d3b29a01137670e66d10b11fb5645a735aeaf0314023d8e289e8f95deb`

唯一一次只读挂载中，挂载App与封存App的34文件、16目录及执行位精确相同；27资源、18 worker源与冻结Git内容相符。schema 4 / release protocol 2、编译内完整manifest、上游原始锁与签名后摘要分离、1.0.0/build15、arm64、最低系统15.0声明及bundle ID均通过。精确树无额外工作库、凭据文件或外部Codex程序；检查器未发现指定构建路径、Vite origin或非系统开发库依赖。卷内文案、Applications引导及Guide/Notices指定完整摘要保持。

本次自有Node、CLI、App、DMG四项原strict验签均通过，实际嵌入叶证书双pin、自签名身份、有效期及codeSigning用途匹配；Node仅allow-jit，CLI/main和DMG为空entitlements，DMG不要求runtime。检查前后候选摘要保持；finally中唯一detach成功，核本次挂载数为0，不声称系统其它挂载不存在。首轮检查exit0、failure=null，私有首次日志和结构化结果均保留于本worktree `.local/candidate-16-independent-review/`。

Root构建exit0、临时链清理、清理后严格验证与构建smoke只按其封存收据归属Root，A未重做这些操作。Gatekeeper保留Root实际exit3/accepted false，本次未复跑或算作通过；没有公证或公开分发声明。仅运行项目检查器和只读验证工具，未执行候选App、随包Node/CLI、SDK、登录或模型，未查询模型Keychain条目、真实数据或签名私密材料，未修改宿主配置或产物。GUI入口、安装、真实凭据可读性、API连通及其它运行验收均未由本次证明。
