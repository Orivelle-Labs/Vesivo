# 模型接入与凭据

Vesivo 提供自配 API 和可选本机 Codex 两条模型路径。保存配置、核对资格和真正推理分别发生；不因连接失败自动切换服务、账号或计费方式。操作步骤见[使用指南](../phase4/user/guide.md#选择模型)。

## API

当前 API 路径使用支持工具调用的非流式 OpenAI Chat Completions。远程端点要求 HTTPS，本机服务可以使用环回地址；地址校验、凭据和请求状态由 [ModelStore](../../src-tauri/src/model.rs)维护，协议和响应归一化见 [agent_model.rs](../../src-tauri/src/agent_model.rs)。不把接口外观相似当成完整兼容。

密钥只经原生保存至 Vesivo 专用系统钥匙串，界面保存后清空输入，不向随包连接 worker 提供原密钥。同服务修改模型可保留原密钥引用。钥匙串读取有独立取消、期限和目的校验；取消或超时不伪装为凭据已删除，也不重置系统钥匙串。

固定文本最小测试证明对应请求连通，不能代替工具闭环。HTTP 422 等拒绝需按当前服务核对精确模型名称与权限，不能自行换成同系列另一个型号。

## Codex

当前产品固定目标为 ChatGPT.app 中的 Codex `0.171.0-alpha.13.2`，准确安装路径、版本和鉴权条件见用户指南。它不随 Vesivo 分发，不选择任意 PATH 可执行程序或包装器。

原生层只读使用 `~/.codex/auth.json` 的已有 ChatGPT 访问令牌及账号标识，通过内存鉴权交给隔离 SDK；不复制整份文件，不传宿主 refresh token，不替宿主续期。`CODEX_HOME`、配置、安装标识、工作目录、缓存和临时状态由 Vesivo 独立管理，不加载宿主全局或项目 AGENTS。

固定内嵌规则来自 [vesivo-codex-v1.md](../../src-tauri/instructions/vesivo-codex-v1.md)，保存时核对规则 ID、版本和摘要。重启、鉴权主体、程序、模型或规则变化后重新核对及审阅委托。管理策略不明确或运行环境不兼容时停用该路径，不通过修改宿主配置继续。

[codex.rs](../../src-tauri/src/codex.rs)、[自有配置](../../src-tauri/src/codex_owned.rs)、[沙箱](../../src-tauri/src/codex_sandbox.rs)与[外部运行环境](../../src-tauri/src/external_runtime.rs)共同约束启动。随包公有 CA 不代表支持组织私有 CA，也不把本机鉴权等同于离线或免费推理。

## 用量与变更

模型上下文传输需获准。已用计数、缺失/矛盾用量和未知冻结持续保存；模型配置变更使旧委托重新审阅，不退还调用或复活已取消任务。API 与 Codex 的预算语义见[代理与任务](agent.md)。
