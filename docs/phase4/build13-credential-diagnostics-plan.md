# build13 凭据诊断增量

build12 已批准的单次测试结束：新增1次生产尝试在60061ms以折叠后的凭据诊断失败，工具和第二回合均未执行。所有测试许可已撤销，应用正常退出。累计模型4/8、未知冻结46165（11200＋11440＋11756＋11769）；这些历史记录及冻结不因下一版本诊断更准确而退款或重写。

下一项项目内工作是补足可定位的固定诊断。它不等于修复了系统钥匙串访问，也不把60061ms当作已经证明的超时或死锁。

最小实现：凭据线程保存5个固定内存阶段 `not_started/gate_wait/metadata_check/vault_call/result_fence`；失败区分 `timeout/job_failure`，仅Vault返回点另分 `returned_item_not_found/returned_user_cancelled/returned_interaction_not_allowed/returned_auth_failed/returned_other`。共15句固定Native auth文案，经既有桥的精确白名单转换成 `model_auth_credential_<stage>_<termination>`。阶段只证明Rust经过调用点，不证明系统服务收到请求；其它系统状态折叠为other，不发送原始状态/错误文本、密钥、service/account、路径、实际hash、ID或上下文。

只在推理内部的 `Vault::get_for_inference` 使用新分类；默认委托既有get，SystemVault覆盖仍只执行一次实际读取。普通get、模型设置的原固定测试及其它调用保持旧文案。取消仍是process；元数据/绑定的permission或conflict不伪记为系统返回错误；旧generic诊断继续兼容，不能倒推新阶段。不新增IPC字段，不改变60秒绝对期限、单实际作业lease、迟到密钥清零、HTTP前fence、沙箱、权限、外部程序专用配置、预算或自动重试。

最少验证与完成条件：合成Vault即时错误/成功、有限词汇与未知状态脱敏、必要既有期限/取消/单作业/迟到零HTTP及localhost成功路径通过；桥接到真实本地任务账本的固定分类、伪造拒绝、未知冻结/取消/无重试保持。Root桥接3份必要测试首次29/29，Native改动仍须以最终字节验证并由非作者审查。不同修订的测试结果不简单相加，不重跑未受影响旧产物。

通过后按既有同证书流程准备1.0.0/build13及新源码冻结、App/DMG摘要，保留全部旧候选、已安装build12和冷备；新产物单独复核，升级与运行记录另列。当前文件不声明已构建、签封或安装build13，也不把未运行项记作通过。

飞书11/11、身份20/20及上一单次测试均已结束。这里不新增恢复、身份、消息窗口、模型、Keychain实测或其它外部调用额度；需要新的真实验证时，先给出对应具体产物和量化增量，取得本人批准。Codex、干净用户、完整凭据升级、无兼容SDK环境、菜单与真实睡眠等原缺口仍保留；不授权main收口、push/tag、上传或公开发布。
