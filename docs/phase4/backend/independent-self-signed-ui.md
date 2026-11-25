# B 独立审 C 自签名范围、gate 与局部说明

2026-11-25，非作者 B 只读 `.worktrees/vesivo-self-signed-ux` 的 `7251fe2` 完整新增差异，随后窄核固定 `1a8ea33` 的 seal schemaVersion 修正；基线 `3b9d74b`。结论：固定后 **0 实质阻塞**，可集成。schema marker 是 C 作者主动发现并修复，没有冒称为 B 的发现。

schema2 固定 scope 与提交的本人决定逐项相等，只替换两个 Apple 行并将 macOS15 实测标 removed_by_owner；其余 15 项必要案例全为 not_run。改 scope/删行/误记 retired 行 passed、给真实案例随意填来源、降级 schema1 均不能关闭 gate。旧 DeveloperID 函数体和 Accepted/两票据/15 要求保留，旧矩阵经独立字节比对确为基线原件，当前自签名 config 不允许借旧 scope 通过。

gate 要求 schema1 真正 self_signed_sealed_acceptance_pending seal、固定四字段证书 pin 及 DER 的 SHA256/SHA1、notarization 精确 `{performed:false}`，最终 DMG 路径/摘要和 app 完整文件/目录/执行位、manifest4/protocol2/sourceCommit/signer 均绑定。每个实际拥有 JSON 对应同一 scope/case，actual:true/simulated:false、必要来源和三个最终 native/manifest/DMG 摘要；非作者项另需 nonAuthor:true/0 阻塞。受限项目路径拒链接/多链接和过大 receipt，错误不回显内容；无运行、签名、上传或凭据接口。最终检查仍必须调用主的新 `inspectApp` / `verifySignature`，不是靠旁 manifest 或手写 passed。

C 工作树的主 helper 仍为基线；此是已明确交接的集成依赖。其合成 gate 负例证明拒绝合成输入，不能证明新 helper 的实际自签名成功分支；本审也不拿它当实际证书/最终 DMG 验收。主独立实现/测试与真正产物核验仍需完成。

局部 UI 仅增加 build/config 绑定、预期证书、自签名/未公证/本人单应用批准及最低系统声明披露，无新自动调用或模型默认变更；CSS 与主布局未改。帮助/指南保留预算、未知冻结、上下文传输与 Keychain 限制。独立读取 [Apple 当前官方说明](https://support.apple.com/en-us/102445)（页面日期 2026-05-27）确认：可信且未被更改的未公证/未知开发者应用可能由本人经“隐私与安全性”批准为单应用例外；损坏/更改告警与此不同。C 没有建议移除隔离、关闭 Gatekeeper 或添加全局证书信任，组织限制也保留。该页面不保证本自签名产物在实际主机获准。

独立重算 C 收据列的 10 个输入及 2 个生产前端输出摘要，全部匹配；旧矩阵与基线精确相同。作者已报告原 13 gate、2 Vue 模板、typecheck/build，以及新 schema marker 的原目标组 1/1；B 完整读其断言而未重复同状态执行，不相加为 14 个独立 gate 用例。没有沿用旧截图冒称本轮 GUI。

详细来源见 [独立审查收据](../../../evidence/phase4/backend/independent-self-signed-ui.json)。本审没有系统设置、App/SDK/模型/飞书/Keychain/签名/Apple 提交；最终源码/真实签名运行/安装及 6/7/8 仍需主的直接证据。
