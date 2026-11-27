# Build 16 / candidate-17 独立产物核对

仅对Root的新签封产物、封包验证及来源绑定作非作者审查，0个未关闭实质问题。A是Native实现作者，不以本记录独立验收自己的实现；C的源码审查另有归属，未在本次重复源码测试或运行smoke。

冻结源 `1281fcc84f903900fdcb7d5e9a28aac83bb02dc2`、Git tree `9c1955026ed24ffff6ce3516e6487ad87b52c581` 与实际artifact相符。新字节绑定：

- Native：`3c49d3a3aa94db80295509a00bfe0d4056d28f2937b544abda0e006603e32ad4`
- 编译内及磁盘manifest：`1fe9616fb5cbc0e36f768917d9d7cd880ab6aa1b27a93647ff0ed3ed55585804`
- DMG：`8bce917284f3d65fbfeac5ee7e268f9cbcc6c56d3f1239eb5087059cb29b0a0c`

唯一一次只读挂载中，挂载App与封存App的34文件、16目录及执行位精确相同；27资源、18 worker源与冻结Git内容一致。schema4 / release protocol2、完整内嵌manifest、上游原始锁和签名后摘要分离、1.0.0/build16、arm64、最低15.0声明及bundle ID均通过。精确清单无额外工作库、凭据文件或外部Codex程序；检查器未发现指定构建路径、Vite origin或非系统开发库依赖。Guide、Notices、卷内说明和Applications引导均按指定完整摘要/清单核对。

Node、CLI、App和DMG四项原strict验证均通过；实际嵌入叶证书双pin、自签名身份、有效期及codeSigning用途匹配。Node仅allow-jit，CLI/main/DMG为空entitlements，DMG不要求runtime。检查前后候选摘要保持，finally中唯一detach成功，核本次挂载数0。首轮检查exit0、failure=null；私有来源保留于本worktree `.local/candidate-17-independent-review/`。

Root临时签名链清理与清理后strict只按封存artifact元数据归属Root，A未查询Keychain库存或私密身份。Gatekeeper仍归Root实际exit3/accepted false，未公证，本次不复跑或提升为通过。只执行项目检查器和只读验证工具，未执行候选App/Node/CLI、SDK、登录、模型或真实Keychain值读取，未改宿主配置、旧15产物/安装或新封包。GUI、安装、真实可读性、API/Codex、生命周期等运行验收均未由本次证明，也不产生后续许可或预算。
