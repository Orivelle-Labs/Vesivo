# API 凭据等待期限非作者审查

C 只读审查实现 `fa26661abd3cb55d63fa1976f74543a8538f84c4`、最终代码 `26e8e81427574e6f4430a7dd346ce5c20f7f35a9`（基线 `21fa00882fe895a1d7498d4c70ceb8dd00ec87df`）及作者文档截点 `287eecdb751c5595139e5cf2b5e62dd2d72d71b4`。本范围内0个未关闭实质问题；C发现的旧 Worker 测试 macOS 属性误移已由作者单独恢复，见下文。C 未重跑任何目标、启动程序或查询真实凭据/系统服务。

请求先经过既有验证（期限1000–60000ms），再建立一个 std 绝对 deadline。API 外层 timeout_at、凭据线程的检查、HTTP 前检查及 reqwest 剩余预算都使用该 deadline，没有在读完密钥后重新给一次完整期限。取消仍由原 Cancel 原子值/Notify 和 ActiveCall 清理处理；原 current、generation、fingerprint 与 HTTP 前后授权检查保留。凭据期限返回既有固定 auth 文案，HTTP 期限仍为 network，不输出系统错误或密钥值。

每个 Store 的 CAS 槽最多允许一个凭据读作业。专用 std 线程持 Store Arc 和 RAII lease，等待 secret_gate 后、Vault前、成功结果包进 Zeroizing后，均检查取消、deadline、receiver关闭。timeout/cancel结束 infer 等待时不会提前释放仍在途的读槽，也不会排出更多后台读取；send失败返回的 Zeroizing 载荷同样 drop。该线程不发 HTTP。返回到 async 侧后，current/cancel/deadline/fingerprint 再检查，迟到密钥不能据此重新启动 HTTP。未使用会被 current-thread runtime 析构等待的 Tokio spawn_blocking 工作。

底层同步 OS 凭据调用仍不可强制中止；及时返回不等于读线程已经结束。原读取未结束时，新 API 凭据读返回 conflict，lease保持到读取/交付或丢弃收尾。这里只证明这一等待段和受测回包链的边界，不声称任意同步 SQLite、metadata、管道 I/O 的全局硬墙钟，也未整体重构 save/test/clear 等同步操作。

C 核到 inference_secret 仍在原 secret_gate 内核配置与指纹，DB查询的 guard不跨 Vault；API metadata 不取该 gate，也不读 Vault。Worker 的生产 begin_model、runtime Drop、sync_model_metadata、model_reply 全部与基线逐字相同；新的 fixture 预注入 API ready metadata，实际通过当前链路在假 Vault 仍阻塞时回到项目 Node 的 JSONL 通道。最终严格计时从发送 start 前开始，保存日志为1011ms，涵盖 runtime析构及后置metadata步骤。它使用缓存 Node和占位CLI，并非签名App或真实SDK；Node服务串行等待/预算语义由B另审，C不以本记录替代。

有效晚 key 的两个聚合 fixture 保持 current/策略/指纹有效直到释放。cap/gate例核到槽仍占用、重复读冲突、取消的gate等待者0次API读；Worker例核到 auth失败回包先于释放。lease清空后各观察100ms，受控 loopback 接收数均为0。原首红的非UTF8 key只是额外阻断HTTP，不能独自证明有效晚key安全。late分支与模型回复序列化无密钥、原错误或新增日志输出。

| 保存批次 | 归属与结果 |
| --- | --- |
| 26de 首红 | 原生产实现上1个聚合目标预期失败；deadline1505ms/cancel305ms均未在释放前返回，先释放并回收fixture才断言。 |
| first-green | 2处旧Codex fixture签名未适配而编译失败，未执行测试。 |
| 适配后首绿 | 原红1/1；deadline1003ms/cancel0ms在释放前返回。 |
| cap 默认工具沙盒 | 原红加lease收尾版通过；cap在loopback bind即EPERM，尚未进入推理/Vault。 |
| 正常权限 cap + Worker | cap/gate首过；Worker在初始metadata阶段unknown，尚未进入模型/Vault。原stderr/拒绝路径未捕获，EOF/通道结束只是作者推断。 |
| canonical fixture | 规范化项目fixture根路径后Worker 1/1；该批计时从Vault进入开始，未冒充完整窗口。 |
| 最终严格窗口 | Worker + 4旧API + 2旧Codex/mock，7/7、129 filtered；Worker从start前计时。 |

合计3新唯一 + 6既有 = 9个已有通过目标，来自不同批次；不是一次9/9，更不叠加内部场景、重复执行或compile-only。C已实际阅读十份保存日志并逐项核SHA-256，保留全部首红、编译/工具/fixture失败来源。原始日志、四个最终源与作者收据绑定见 `evidence/phase4/ui/api-credential-deadline-independent.json`。生产函数从首个可运行绿例之后未变是作者的来源说明；C直接核对的是固定最终源码、日志与fa→26e增量，没有凭空补造中间binary或源码快照。

C发现新增Worker测试占用了原旧测试的macOS cfg，导致旧 responsive 测试的属性缺失。作者 `26e8e81427574e6f4430a7dd346ce5c20f7f35a9` 仅补回一行；C对照fa窄复核关闭该发现，两个测试都仍macOS限定，生产代码及被测函数体未变，按Root指令未重复macOS同态。Codex共同mock Fixture显式选择既有 unmanaged_fixture，两个旧调用适配Arc/check；只在cfg(test)路径，生产Native策略默认、沙箱、Codex及NodeRuntime源码不变。

真实61.519秒失败的阻塞位置与HTTP是否发出仍未知，合成首红不证明实际Keychain因果。原真实动作已停止，22640冻结未读、未改、未解释为实耗或退款；此记录不增加许可或自动提升真实验收。C无App/SDK/CFPrefs/Keychain/profile/实时DB/ps/网络/模型操作，也未签名、安装或执行测试；后续签名产物和真实回合必须有各自证据。
