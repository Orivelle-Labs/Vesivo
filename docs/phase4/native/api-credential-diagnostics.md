# Native 模型凭据与响应脱敏诊断

build18 的请求结果分类已完成源码交叉审查、离线验证、签名安装和生产失败实测。首回合保存 `model_http_422`，工具为 0；这只证明收到 HTTP 422，不证明模型成功或具体拒绝原因。详见[本轮结果](../../../evidence/phase4/build18-api-result.json)。Native 只生成固定 HTTP 数字词汇及固定角色、拒绝标记文案；Node 桥按 kind 和整句精确白名单派生诊断码，保存在失败回合的 `usage_json`，任务显示相应固定原因。

| 诊断码 | 能证明的范围 |
| --- | --- |
| `model_http_NNN` | Native 收到该 HTTP 状态；不证明服务端已执行模型或未计费。 |
| `model_response_role_invalid` | 返回的消息角色缺失或不符合协议。 |
| `model_response_refusal` | 返回包含字符串拒绝标记，包含空串；现有拒绝语义保持。 |
| `model_request_mode_not_api` | 取钥前的当前接入模式检查未通过。 |

错误正文、请求正文、URL、headers、密钥和外部伪造诊断字段不进入这些记录。原 auth/Codex 分类、请求参数、期限、用量结算和冻结规则保持。旧 build17 的 `unsupported` 已丢失具体分支，不能事后改记为某个新诊断；当前真实失败及[修复来源](../../../evidence/phase4/model-response-diagnostics.json)分别记录。

下一份 build19 源码仅增加私有 `error.httpDiagnostic`，含 `httpStatus`、35 个已知 `errorCode` 加 `unknown`，以及 8 类 `parameter`。Native 对错误 JSON/固定 Edge 错误码 header 有界读取，最多 8 KiB / 1 秒且不超过原绝对期限；超界、损坏或读取失败安全降为未知，已收到的 HTTP 状态保留，取消与配置变化仍优先。Node 必须先核对原固定文案、kind 和同一状态，再接受完整闭集对象；原文案和 `model_http_NNN` 保持，仅在失败用量记录增加独立的安全字段。公开 IPC、请求格式和预算未改变。JSON `code:null` 视为未提供，已由首轮用例覆盖固定 header 回退；非 null 的非字符串仍安全降为未知。新增 Native 3 个聚合目标及 Node 5 个目标首轮通过，非作者终审 0 项实质问题，签名 build19 已封存并完成包装字节独立复核，尚未安装或真实验证，见[源码与来源](../../../evidence/phase4/http-rejection-detail-source.json)。

以下为此前凭据阶段分类的实现及验证截点。

代码固定于 `47f9936e4c759f1814e3845670dc6716718d8f62`，仅两份产品rs及一处旧Codex/API合成fixture参数适配。A为Native作者；此为实现及离线验证记录，不是独立验收。Root另负责精确桥白名单。Native仍只返回kind/message；15个静态文案由5个stage×timeout/job_failure及vault_call专属5个returned桶组成，不增加任意diagnostic字段。SDK四个状态常量及其余other只映射固定词汇，原OS数值/文本、账户、service、路径、URL和密钥均不进入诊断。

普通SystemVault.get/model.test保持原文案；仅get_for_inference在同一次Security读取返回错误时分类。marker只表示Rust到达点，期限采最后marker，不证明系统服务接收或具体阻塞根因。元数据/绑定错误、取消、单绝对期限、单在途lease直至真实结束、迟到Zeroizing丢弃、发送顺序、预算、权限、沙箱、机器策略均保持；无自动重试。过去generic失败不能被倒推为新阶段。

最终7个唯一目标通过：新增词汇/未知status/canary1、合成凭据成功/错误/metadata保护1，以及旧deadline/cancel、cap/gate/有效晚key零HTTP、HTTP成功、Worker整体回包、Codex/API选择各1。Worker在fake Vault释放前1012ms回包；有效迟到key的loopback连接数0，lease在真实合成作业结束后确认清空。所有输出来自合成Vault、项目JSONL/假Codex及本机loopback；无真实Keychain、CFPrefs、SDK、远端服务、GUI、签名或安装。

保留两个执行/审阅修正：首纯2过后发现普通getter文案影响面，收窄入口并对最终字节重验纯2，不叠加次数；旧Codex目标首选择器误用codex::tests，0test/exit0被计数检查识别并排除，只改process_tests后1/1。其余目标首过，无行为断言失败；Cargo零测试bin亦不计通过目标。日志、命令、源/二进制/公开SDK缓存摘要及精确私有位置见同名JSON，原日志不覆盖。
