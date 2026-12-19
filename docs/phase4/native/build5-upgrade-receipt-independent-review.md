# build5 安装与截点数据独立审阅

本轮限定审阅为 0 项未关闭实质问题。A 未执行 Root 的 operator、App、SDK 或数据库，也未观察 GUI。Root 执行及 GUI/进程结果均按其结构收据归属；A 直接读取项目私有 before/after JSON，在内存完成独立比较，并核对来源和 SHA-256。

冻结源为 `fbfdfae1e7cbea59214407cfd5b3566f7caa5e94`，tree 为 `ddf4ec0d29a0b222ad5cbf57210df724138853b2`。安装收据与 build5 的 Native、manifest、DMG 三摘要绑定一致；执行收据绑定当前 installer 源，staging 的 27 个资源、34 个文件与签名成功均为 Root 记录。旧 build3 备份路径有记录，本轮未另查其实际目录或重验 App/DMG。

独立内存比较覆盖前后 3 库、33 表及 schema/table 集合。32 表完整内容一致；`client/settings` 唯一差异为 `revision`，其为安全整数且递增，其他设置完全一致。独立从 after 截点计算 paused=true、agentEnabled=false、unknown hold=11200、历史模型调用=1、任务=1。Root operator 遍历全部库与表、比较全行，并单独严格比较 settings（仅 revision 允许非递减），且固定断言 3 库、33 表。未打开 SQLite、Vault，未输出原始行、账号、配置值或默认目录。

额外父 sandbox 启动失败被保留：Root 记录 Native=1、worker=0、GUI 未就绪；嵌套 probe stderr 的实际摘要与原失败及补充分类一致，精确静态错误为 `sandbox-exec: sandbox_apply: Operation not permitted`。原 receipt 的 regex=false 未被重写，后续分类未重执行 probe。移除额外父 policy 后，Root 记录同 Native 摘要、同项目 profile/env keys 正常启动为 Native/worker 各 1，产品子进程 sandbox 未变。本轮不能证明无可用 Codex 环境下的真实 API 路径。

Root GUI 收据记录 build5、paused/agent off、既有取消任务和记忆、API 配置元数据及未勾选的局部归档确认；没有读取密钥值、启动模型或调用归档/恢复。GUI 退出后 AX 读取意外启动默认 profile 的新实例，Root 仅用 worker cwd 元数据分类并正常退出。该偏差保留；最终自有进程 0、无 operator signals 为 Root 收据结果。默认 profile 可能发生的初始化/更新未审计，不能声称未变化或已回滚。

身份上限仍为已批 14，15 的提案已撤回；模型上限 8，本 scope 新调用 0，历史 1 次保留。此记录只关闭安装绑定与捕获数据比较的限定审阅，不代表密钥/Keychain 往返、完整生命周期、clean user、首次授权、真实 API/Codex 或 main 验收。

完整输入摘要、33 表规范化摘要证明与观察归属见 `evidence/phase4/native/build5-upgrade-receipt-independent-review.json`。
