# build15 候选封装范围

2026-11-27。本机 API 凭据核对源码已显式 no-ff 合入 develop `7198e89b08e72466f77bb35d5523da04c07dbf53`，组合实现 `e8a0677f7116d6b71025b297e36f92b27702bef2`，B 对固定增量的非作者审查0未关闭实质问题。见[源码结果](local-api-credential-check-source-status.md)。当前安装仍为1.0.0/build14。

本轮只将已审实现与两个 build 元数据14→15冻结为1.0.0/build15，再生成新的 `.local/phase4-self-signed/candidate-16`。保留旧产物。bundle ID、规范数据路径、凭据 service 派生、schema、资源协议4、27份资源/18份worker及声明最低15.0保持；Native新增仅本机读取核对和定向停止，原生产 infer/SystemVault、宿主配置隔离与预算保护保持。UI新增手动入口，未改既有模型配置或 ready 语义。

最少检查是版本元数据一致、冻结源清洁与审查绑定对应、locked/offline 构建、原始来源锁与签后运行摘要、必要嵌套签名/最小 entitlements、严格签名、随包 Node/V8/SQLite 与 CLI 固定版本 smoke、DMG 最终字节及非作者产物核对。不重跑已通过的 Native12或UI11个定向目标；构建产物本身仍须新核。CLI版本 smoke 单列构建检查，不记成账号或模型实测。

继续使用 Downloads 中同一 `Vesivo Code Signing` 专用身份（证书 SHA256 `52d05880a379f30004fbc4de8e263a4985175d5cbff61aadb29d9e637313687a`，SHA1 `1792602f2178cc07189c060407dca3cfde703e79`）。私钥/p12/密码不入Git。沿既有签封许可使用项目临时签名链，finally清理并核默认链/搜索状态及清理后严格验证；不设置默认链、信任或隔离例外，不提交Apple公证。实际Gatekeeper结果如实记录。

本轮封装不启动 Native App，也不读取模型密钥、启动飞书/Codex流程或发模型请求。签封用的专用身份与模型凭据访问分开记录；累计模型5/8、未知冻结57833、飞书12/12、身份22/22不变。构建失败保存首失败，不覆盖旧run或把旧包作为本轮结果。

产物复核通过后，按同一 App、受控数据和证书的既有本地升级授权另列具体安装算子与前像，保留旧14 App和完整冷备，核本地暂停/off、数据保持及正常退出。实际钥匙串读取待安装版和单次计划可审阅后另获本人批准；不因未用模型回合或这次封装自动触发。实际托盘和本人睡眠仍not_run，原其它首发缺口继续保留。main、push/tag、上传和公开发布不在本轮执行。
