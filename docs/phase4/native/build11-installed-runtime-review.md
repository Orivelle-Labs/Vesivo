# Build11 安装后保存材料独立审阅

限定结论：0 实质问题。审阅基线 `f36124cd2c413041bb7613677af1e05a62f8a3fd`；签封来源 `8457df840b5483b4ed8786fa781dbbeb0e2900c5` / tree `8d3f9d5bf82756b0a5c4f6a3d912e9c505e6d2a1`，版本 1.0.0 build11。仅新增本说明与公开收据，不改产品或 Root 文件。

| 产物 | SHA-256 |
| --- | --- |
| Native | `2134fbd19df4c4ee5ff047227ef9e22773c1597d4f9fd61b100aff30982e3819` |
| 编译 manifest | `a0931a4dc65a3c002812e9ed6a000e1a9c94619a0b6942b8b1a1dd59490e54a8` |
| DMG | `9374e866447ce8c48e21b620eb388a49718d717ffb1f6b2c4b17a9d829e3a4a4` |

A 只读指定十份保存 JSON 与三个已审操作器，在 Node 内存独立比较 before/after；没有启动 App/SDK、查询 OS、打开 SQLite/实时 profile、读取认证或 Keychain，也没有重跑测试/签名/挂载。GUI、进程、安装和退出事实均归 Root 现场观察，A 核的是保存材料一致性。后续真实登录/API/飞书会话不在本截点。

安装前 binding `02438c70…` 与已封存 candidate12 元数据、prepared、库存/关闭收据、当时只作字节摘要的 ledger、已审操作器一致，新增真实操作许可为 0。C 实物非作者审阅 `27b49d421ca36ae037ca51dfd616ed86586437ce` / 收据 `0bff8907f63f9ed370e837bd2ad5535a6d8e35c668e227057cbe9b08fcd52998` 独立绑定相同来源与三摘要；A 没有重复该实物验证。

此次 prepare 复用 build10 失败流程关闭后的完整冷备。首次新增 Native 全等断言确实停止并保留首脚本/失败/after；A 随后在保存 JSON 发现两条新的 Native receipt，同时发现 client.requests 两条配对 native.bump。v2 未执行。v3 仅接受这两条精确方法/状态及匹配 request_id 集合、总数各 +2，旧行与其它表全同，settings 仅 revision；收据标签已在执行前改为 historicalClientRequestsExact。v3 复用首次 after，没有重采集。新备份保存收据为 78 项、6 处权限收紧、2 种固定 vendor 链接原样且不跟随，完整库内容/源保持；这些是 Root 执行与保存材料，不冒称 A 读取备份树或 SDK/auth 内容。

安装操作器保留旧 build10 App，仅同盘 stage 原子替换失败时恢复旧 App；之后收据或 detach 失败会报告失败并保留原故障，不宣称自动降级。保存 staged 检查为 27 资源/34 文件/3 签名记录且 ok；mount 保存收据 attachAttempted/ReturnedSuccess 均 true、detach 0、已卸载。A 未自行验签或操作 mount。

独立全表比较确认 3 库、33 表，32 整表逐项相同；唯一变化为 client/settings/revision 且非递减，settings 行形状/键集合和其它值全部相同。历史 model call 1、冻结 11200、tasks 2、paused=true、agent=false、连接 unverified 保留；该数值是已有账本保持，不是本轮新增模型调用或费用证明。Native receipts 与 client requests 在这次 11 升级 before/after 内也全等。

Root 保存启动记录为 1 Native + 1 worker；spawn/parent/worker group 与正常退出记录的同一 PID 对一致。GUI 观察版本11、暂停/代理关、旧取消任务2/记忆1、API 仅配置元数据。Root 正常 CmdQ 后精确旧 PID 对均不存在；ps -p 对不存在 PID 的 exit1 是该查询结果，App 实际退出码仍 null/unknown，且没有退出后 AX 读取或终止其它进程。

此记录不证明 DDL/index/trigger、凭据/Keychain/API 密钥往返、完整凭据升级、首次用户、真实模型/Codex/认证导航、菜单/完整生命周期/sleep-wake 或最低系统；A 也不把自己的 Native 诊断实现自审当独立产物审。精确输入/操作器摘要、来源归属及边界见 `evidence/phase4/native/build11-installed-runtime-review.json`。
