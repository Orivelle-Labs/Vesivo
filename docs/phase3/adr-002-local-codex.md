# ADR 004 · 三期本机 Codex 接入（历史）

三期曾让 Vesivo 通过本机 Codex 使用已有订阅。原生端核验指定安装、身份和模型，代理仍在本机校验工具、会话和资料权限。该方案把外部程序版本、登录状态和进程隔离纳入了运行前提。

[早期工程记录](../../evidence/phase3/local-codex.json)在签名和真实推理前形成，后续的[受限观测](local-codex-review.md)与[真实业务验收](real-acceptance-plan.md)分别保留。当时的安装条件和调用许可已结束。当前青雀使用 [API Key 或 ChatGPT 登录](../architecture/models-and-credentials.md)。
