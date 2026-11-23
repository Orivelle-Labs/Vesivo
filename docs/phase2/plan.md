# 第二阶段实施与最少验收

基线：`1b4ac84`。总分支 `feature/vesivo-phase2-client`，worktree `../.worktrees/vesivo-phase2-client`。不覆盖既有 worktree/私有数据、不推送、不合 main、不 tag、不发布。必要条件与独立审查全部成立后才 `merge --no-ff` 到 develop；未完成条件须保持未验收。

## 顺序

1. 核对一期、设计、工具；提交 ADR/IPC/根工程及所有权基线。
2. 从基线建立三个独立功能分支/worktree，实际并行实现 UI、Rust 原生宿主、验收；主实现 JS 产品服务/配额/连接及运行资产。
3. 主串行处理依赖、锁与公共契约，审阅并显式合并子分支。
4. 完成离线、打包、实际原生与视觉检查；拿到具体新许可后才做必要的真实接入/模型验证。
5. C 独立审查 A/B/主的实现，主审查 C 的测试与证据；修复阻塞后做对应回归，准确交接。

## 文件所有权

|角色|专属目录/文件|分支/worktree|
|---|---|---|
|主|`shared/`, `src/client/`, `tools/phase2/prepare-assets.mjs`, 根 package/lock/config、`config/runtime-lock.json`、ADR/计划/最终交接；一期必要变更由主处理|feature/vesivo-phase2-client / vesivo-phase2-client|
|A UI|`client/` 全部 Vue/TS/CSS（不含 shared）、`docs/phase2/ui-notes.md`|feature/vesivo-phase2-ui / vesivo-phase2-ui|
|B 原生|`src-tauri/` Rust/config/capabilities/icons（resources 为主生成，禁止提交）、`docs/phase2/native-notes.md`|feature/vesivo-phase2-native / vesivo-phase2-native|
|C 验收|`test/phase2/`, `tools/phase2/acceptance*.mjs`, `evidence/phase2/`, `docs/phase2/acceptance.md`, `docs/phase2/review.md`|feature/vesivo-phase2-acceptance / vesivo-phase2-acceptance|

真实账号/浏览器授权/有副作用动作只由主协调；agent 不读取一期私有内容、不收发真实消息、不改 Keychain、不联网探测账号。契约变更先向主提出。根锁文件只由主生成。

## 完成门槛与证据类型

|#|最少检查|类别|完成条件|
|---|---|---|---|
|1|一期91回归 + strict gate|离线 / 静态证据gate|全部通过；不改历史证据|
|2|TS/Vite生产构建、Rust编译/必要测试、新worker集成|静态 / 离线替身|无mock回退/源码路径/密钥，版本锁定|
|3|独立.app、开发PATH受控、无Vite|真实macOS客户端|实际启动并验证随包Node/CLI；记录路径/架构|
|4|GUI本人连接与恢复，部分scope/exit3/失败/取消/重启/换号|离线替身 + 浏览器 + 真实客户端/飞书|真实与替身分列；首次开通/组织缺口保留|
|5|绑定、发现/选择、许可、撤销/到期/累计额度/重启、写入关闭|离线替身 + 获新许可后的真实飞书|边界测试通过；真实调用计数单列|
|6|模型保存/改/删/重启/不回显、固定最小连接测试|离线替身 + 真实客户端/模型|声明协议可用；真实端点须独立许可与证据|
|7|版本迁移、重启、账号隔离、正文删除与保留账本、彻底清除|离线替身 + 真实客户端|语义准确、无正文暗留/无unknown重放|
|8|关闭/常驻/恢复/单实例/暂停/退出/子进程/睡眠恢复|真实macOS客户端（模拟仅补充）|每项直接观察；不可观测项保留缺口|
|9|五页/连接引导、浅深、同窗口布局|静态设计 + 真实客户端截图（浏览器补充）|忠实定稿，生产空态真实|
|10|安全与正确性独立审查|静态 + 相关回归|阻塞项关闭，主复核C自身变更|

同一未变状态不重复验证。必要真实条件未成立，不标第二阶段完成，不以模拟替代，不提前进入第三阶段。
