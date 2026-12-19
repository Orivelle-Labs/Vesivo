# build3 实际产物独立静态审查

本审查直接读取 `candidate-04` 已封存 App、DMG 和 artifact.json；冻结源码为 `b87995868f50dfcf37f683c206fab62265d7546d`。审查人未执行本候选的构建、签名或封存；此前参与过部分 Native 实现，因此这里的独立源码结论限于冻结 Git 与最终产物的对应，不把自己的实现改称非作者行为审查。

实际三摘要：

- Native：`678ee7da1afb8c203d0b98607dfd201c8e671b20117235c6b86d2b5a67500961`
- manifest：`e7338ea5e6b5e25c3fcae2b60fa10d38afa12773a18875dccb7575741d8cc535`
- DMG：`4bf5352877b0b85be48b29584c6dc1360f054f3cddcc93c523a681bab0347d0b`

实际 34 个文件、16 个目录及摘要/执行位精确匹配封存清单，没有链接、特殊文件或硬链接别名。schema4/protocol2 的 27 项运行资源通过原严格检查，18 份 worker 源码逐字等于冻结 Git。磁盘 manifest、原始 Node/CLI 锁、源码审阅表、release 配置和 Vesivo 独立规则原文均存在于 Native 字节中。原始锁与第三阶段 `7640951` 相同，签名后 Node/CLI 摘要独立绑定，没有冒充原始上游摘要。

正常 macOS 工具权限下，仅执行原工具的只读严格验签。Node、CLI、App 与 DMG 四项的固定 identifier/leaf SHA1 requirement、实际嵌入证书双摘要/用途/自签名/时效、权限均通过；没有改验签逻辑或 trust。Node 只有 allow-jit，CLI/main 权限为空，App 与嵌套执行文件保留 Hardened Runtime。Info.plist 为 1.0.0/build3、arm64、原 bundle ID；实际 Native `LC_BUILD_VERSION` 为 minos15.0/sdk27.2。公证为 false，不声明系统默认信任。

指南与冻结源逐字相同，图标与冻结 ICNS 相同；指南和完整第三方通知摘要匹配封存值。通知的 56 个 npm、307 个 Cargo 包名/版本及各 notice 摘要头与冻结许可锁一致，未重复完整依赖图重生成。精确清单没有工作数据库、凭据、源码目录或外部 Codex；未发现本人 checkout、签名材料目录或 Vite 标记。Native 保留预期的固定外部 SDK 代码路径引用，这不是打包宿主 SDK 或读取其状态的证明。

本次实际审查首轮成功，原始 JSON stdout、空 stderr、方法脚本与 build-version 输出的摘要均保留在公开收据中。没有触碰 candidate02/03，没有修改封存字节或运行 App/SDK、登录、模型、Keychain、签名及挂载。原临时链清理和 DMG 内含 App 比对仅引用作者封存记录，不冒充本次独立操作。

确定阻塞为 0，仅关闭绑定三摘要的 `independent_review` 静态审查项。GUI、生命周期、首次用户/连接、睡眠和真实 API/Codex 路径仍需要各自证据，不能由本审查替代。
