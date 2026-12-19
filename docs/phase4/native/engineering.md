# 原生发行完整性与升级工程记录

2026-11-24。A 在 `feature/vesivo-phase4-native` / `.worktrees/vesivo-phase4-native` 实施，公共基线 `6d21ad0`。原生实现 `928f7db`，交叉审查修复 `f9be28a`，Retina 图标独立增量 `dc7fb7c`。这是离线工程切片，尚无正式签名、公证、最终签名环境启动或安装验收。

## 发行资源协议

新增 schema3 / phase4 资源 manifest，业务 IPC 继续 schema2 / phase3。最终 Node/CLI 摘要与其原始官方下载摘要分别保存；`release.upstreamBinaries` 必须与编译内原始来源锁一致，版本/build/bundle ID 必须与编译内发行配置一致。schema1/2 历史原始二进制摘要规则保留。

实际信任锚仍是编译进主程序的完整 manifest。磁盘 manifest 必须逐字节相同，三份随包配置还须等于各自编译内原文。完整审阅清单当前为27资源，文件和其所有祖先目录都精确匹配；额外空目录、文件、签名旁文件、特殊文件、符号链接、逃逸路径和意外执行位拒绝，没有 PATH/源树/Vite 回退。

B 独立审查发现早期精确文本比较先 `fs::read` 后拒绝链接的问题，已在 `f9be28a` 修复：先逐组件检查目录/普通文件和编译文本的已知长度，再用 Unix 目录 FD 锚定的逐组件 `openat(O_NOFOLLOW)` 打开，复核打开后的类型/长度，至多读取已知文本长度加1。4个文本路径的同内容末端链接、中间目录链接及64MB稀疏超大替换均覆盖；不读取链接目标来认定可信。

## 原生数据库和凭据

确认原实现先提交 schema4，再于事务外插入 generation，后续失败可能留下部分升级。现在建表、版本标记、初始活动模式和 generation 都在同一 Immediate 事务；两项插入显式列名。故障例分别使用错列的 generation/active_model 旧表，核对原 schema2、原模型/凭据账户、started 收据和内存凭据不变，无部分新表；只修复合成表后重复打开保持指纹和收据去重。

未来 native schema 在 chmod 前拒绝，合成 schema5 文件的内容字节和0640权限保持。bundle ID、规范数据目录、以规范路径摘要派生的 Keychain service 和账号归属算法未改。凭据访问失败提示先检查钥匙串授权；未导出、复制或清除真实密钥。旧未签名应用到 Developer ID 的系统凭据访问判断仍需真实验收，同一 service 名称不能证明 ACL 已通过。

Codex 程序、主体/用途/配置/指令核对、low、沙箱、取消回收和未知用量逻辑未改；不从外部应用复制或重签 Codex。原生数据库仍 schema4，不为发行无故升版本。

## 权限、版本和图标

|代码项|准备的权限|准确验证边界|
|---|---|---|
|Node/V8|仅 `com.apple.security.cs.allow-jit=true`|[锁定 Node24.18.0 V8 实现](https://github.com/nodejs/node/blob/v24.18.0/deps/v8/src/base/platform/platform-posix.cc#L151)使用 MAP_JIT；[Apple JIT entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.allow-jit)说明对应权限。正式 Developer ID 环境仍未运行，不能把源码依据当成功实证|
|官方 CLI|空 entitlement 字典|无 JIT/插件需要的已实现路径；正式签名后 Keychain/进程仍待验|
|Rust 主程序|空 entitlement 字典|WebKit 自有进程的权限不加给 Rust host；正式运行仍待验|

只读检查锁定上游 Node 发现其自带多项宽权限（含调试权限）；不能直接保留作首发。发行应使用明确的最小策略重签，保留上游锁，不把新摘要冒称上游原件。未使用临时签名代替正式签名。

Cargo/Cargo.lock/Tauri 为1.0.0、Tauri bundleVersion为1，最低声明15.0和 `app.vesivo.client` 不变；Hardened Runtime 明确开启。根 package/锁由主维护一致。三份 entitlement plist 的语法检查通过。

原128×128、709字节图标保留原样。新增同一5节点圆心(35,35)/(93,35)/(64,64)/(35,93)/(93,93)、半径8、墨蓝 `#375A7D` / 底色 `#F8F9FB` 的代码 SVG；既有锁定 Tauri CLI 从矢量生成真实1024×1024 PNG 和包含1024 Retina图块的多尺寸 ICNS。没有模糊上采样、外部图像、字体或网络资源。已直接查看新图像，布局与颜色保持。生成命令为 `node src-tauri/icons/generate.mjs`，只写项目 staging 和源码图标，不安装依赖。初试系统 iconutil 报 Invalid Iconset，首失败日志保留；最终改用既有 Tauri 内建 ICNS 生成。实际最终包的图标路径/摘要由主的新完整构建核对，不借旧包证明。

## 检查来源

- `928f7db` 完整 Rust：88通过、0失败、1原有OS沙箱例明确忽略，共89例。仅项目合成数据、内存凭据、自有 Node stdio 替身和 loopback 服务，不是真实 Codex/模型/飞书。
- 初次受限运行81通过、7失败、1忽略：6项 loopback EPERM；1项新增旧表回归揭示隐式列名未拒绝错列。保留日志后修复显式 generation 列名，定向通过；自动审批允许项目内合成 loopback 后完整通过。没有降低断言或把拒绝例改为忽略。
- `f9be28a` 在独立审查修复后只重验受影响范围：7个发行资源例及1个参数化迁移例通过，不重复整套。最终源码共90个唯一Rust用例；不将这些重叠子集或未完整重跑的90例表述为新的全套通过。
- 两个受改 Rust 文件的 rustfmt、git diff检查、三份 plist 检查通过；不扩展重排其他既有未格式化文件。首轮 Cargo 显式隔离 CARGO_HOME/TARGET，但未显式设置 TMPDIR/module cache，不能声称其临时写入已全数证明在项目内。后续命令已明确采用项目内 tmp/module cache，未擅自清理项目外目录。
- B 对 `f9be28a` 非作者源码复核关闭两项发现，图标 `dc7fb7c` 窄复核0阻塞；B未独立跑Rust，不冒称独立运行验收。

机器可读命令、计数、源码和日志摘要见 [engineering.json](../../../evidence/phase4/native/engineering.json)。原OS沙箱忽略例保持其历史独立来源，本切片未另运行，不累加或改写。

## 保留的必要缺口

本轮真实签名、公证、Keychain、GUI启动、安装、飞书、模型和Codex调用均为0。证书按本人最新决定暂缓；macOS15、干净用户首次连接、最终签名应用两模型、真实升级/凭据、菜单/退出与sleep/wake仍待取得具体条件并验收。静态协议、向量图标或合成迁移不关闭这些首发必要项。
