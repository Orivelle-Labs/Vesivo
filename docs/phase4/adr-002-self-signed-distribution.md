# ADR 006 · 四期自签名分发决策

[四期分发范围](../../config/release-scope.json)选择 Apple 芯片 Mac、自签名 DMG 和手动升级。[验收总表](../../evidence/phase4/acceptance.json)保留了原条件与实际采用条件的对应关系。

| 原检查 | 当时的处理 | 能支持的结论 |
| --- | --- | --- |
| `apple_signing` | `replaced`，改查 `code_signing` | 用固定的 Vesivo 自签名证书核对主应用、嵌套代码和 DMG 的签名。 |
| `apple_notarization` | `replaced`，改查 `distribution_artifact` | 核对签名后的 DMG、文件清单和最终摘要。未提交 Apple 公证。 |
| `macos15` | `removed_by_owner` | 声明最低系统 15.0，未在 macOS 15 上实测。 |

专用自签名证书没有 Apple 默认信任。该决策的[实机结果与限制](release-candidate.md)只适用于对应产物。新包按[开发与发布](../development/build-and-release.md)核对版本及签名。
