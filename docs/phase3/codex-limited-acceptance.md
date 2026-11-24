# 本机 Codex 前七次有限验收历史（未通过）

后续授权、计数、修复和当前产物以[2026-11-24准备记录](real-preparation-20261124.md)为准。下文保留前七次入口及ac9ceb27包的历史快照；其中“当前”、剩余五次、等待飞书通知等描述仅属于该截点，不覆盖后续扩大授权和结果。

本人已将核对/保存总上限调整为12次、固定推理上限3次，并取消整体时间窗口。当前核对已用7次，推理已用0次；失败不退款，查明原因后才再试，首次推理成功即停止。其他账号及飞书操作继续等本人通知。受控私聊人选仅存于私有授权记录，不据此发现、读取或发送消息。

## 实际入口与结果

单次核对最长30秒，固定测试原生deadline为15秒、整体最多60秒收敛退出。次数是Vesivo入口及明确登记的诊断次数，不是登录HTTP或上游推理次数；官方内部重试没有被冒称关闭。已撤销的整体时间窗口不再阻止当前许可，单次超时及产品策略期限不变。

|入口|产品源码 / 原生摘要前缀|结果|
|---|---|---|
|1：GUI inspect|0274f00 / 54611adc|本地配置预检漏支持官方service_tier字符串；未推理|
|2：GUI inspect|06280355 / d3fb2ea2|本地配置仍拒绝model_providers、marketplaces、desktop三张table；首次诊断只查标量、漏查表分区。已确认自有进程路径为新包；未推理|
|3：GUI inspect|b8dd041d / 91ba7230|启动失败；使用了固定版不支持的remote-control CLI参数；未推理|
|4：GUI inspect|e689536e / 4d3a9648|修正子进程环境后仍unsupported，缺少阶段定位；未推理|
|5：GUI inspect|97f097ad / 6f4fc20f|静态阶段提示“启动探测报告错误，未启动会话”；未推理|
|6：私有startup-only诊断|生产profile为97f097ad|计入同一核对上限；只跑官方one-shot，不initialize/thread/turn。只输出固定分类，确认configLoad错误来自owned空指令文件；未推理|
|7：GUI inspect|db0e05f6 / 0f0f45e3|owned文件改为非空后仍返回process类错误，具体阶段待诊断；未推理|
|保存 / 固定模型测试|未执行|未取得可用的登录/模型核对结果，不跳过核对保存，不提交推理|

所有失败和旧产物均保留。此前25分钟保守窗口、后来20分钟续期以及3次/6次旧上限只是历史，不是当前执行条件。当前仅余5次核对、3次固定推理；没有再次申请已获同等范围。

## 已修复与新发现

- 664ea99 / 集成06280355：允许service_tier字符串；不覆盖原值，非法类型、未知键、强制登录仍拒绝，变化进入配置摘要。
- ad24cba / 集成b8dd041d：仅增加三张已知table，固定openai且拒绝model_providers.openai覆盖；插件/discovery、工具、预算、进程护栏不放宽。A核对固定版provider/marketplace消费者，C核对desktop在已审stdio/config/thread链仅保留与投影；不声称表被物理删除或全仓无引用。
- fa422e0 / 集成e689536e：移除不支持的CLI参数，改为固定版实际消费的子进程环境标记CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED=1，不更改宿主环境或持久远程控制配置。
- 1bb5327 / 集成97f097ad：增加静态startup、initialize、配置、requirements等不兼容提示，不输出原始响应。process类错误尚未分阶段，不能从第7次通用提示推断启动已通过。
- b657ca2 / 集成db0e05f6：固定版model_instructions_file和experimental_compact_prompt_file都要求文件trim后非空，改用217字节自有Vesivo约束正文；合法的instructions=""和developer_instructions=""覆盖保留。没有删除或修改本人指令文件。
- 第7次后A发现遗漏边界：固定版stdio在RPC前初始化owned SQLite，并可能从真实Codex home回填既有session元数据。该读取不在本轮许可；后续stdio实际启动暂停，先查明并封住历史读取。先前入口是否已走到该路径未知，不能写成“从未读取历史”；未提交任何模型thread/turn或真实业务上下文。da62e66已增加专属进程历史读取拒绝及仅元数据的别名检查；实际macOS合成例证明历史read/stat/list与后添文件/符号链接均拒绝，配置、已接受指令、auth、模型元数据和owned DB仍可读。通过的是隔离工程验证，修复后的真实stdio兼容尚未重验。

另一个固定源码边界是EnvironmentManager会在RPC前读取environments.toml并启动已有远程连接。新preflight仅检查存在性：任何存在即unsupported，不读取正文；OS还拒绝后添文件/符号链接读取。主仅被动检查本机该配置当前不存在，没有为该检查启动远程连接；先前GUI入口是否到达EnvironmentManager未知，没有观察到连接证据。

主旧研究缓存的索引元数据对应另一提交，不能整体当作581的版本证明。关键字段与消费者已按固定官方URL逐件核对；采用固定文件链接，不沿用归属错误的网页行号。

固定来源：[配置与非空指令加载](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/core/src/config/mod.rs)、[插件启动门](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/core-plugins/src/manager.rs)、[app-server启动](https://github.com/openai/codex/blob/581161ab41e643d942e1e1b5f561034060bf18e3/codex-rs/app-server/src/lib.rs)。

## 当前可审阅产物

交付：[Vesivo.app](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/deliverables-codex-history/Vesivo.app>)。隔离验收副本：[Vesivo.app](</Users/morton.li/Information Technology/Development/sub2api/.worktrees/vesivo-phase3-agent/.local/native-codex-history-acceptance-app/Vesivo.app>)，沿用原Codex验收数据与失败账本；交付当前仍不可视为接入已就绪。

|内容|结果|
|---|---|
|产品源码|ac9ceb2770991e8947c576fd1b4c212ea6c07d94|
|原生SHA256|ef9a2459e1697d231fcb6d263c7977242ccfbc53de8735d24265e66ea19a2538；两副本一致|
|资源清单SHA256|91db53f01596b83d7acf65001ec3d7e394ff690e794cf81a15122cac922c261a，27资源/18源不变|
|Rust|当前默认53通过、0失败、1OS项忽略；该OS项另行1/1通过；新增10项已计入，不累加子agent定向重复运行|
|OS护栏|v3 profile的新macOS合成例1/1通过，含历史目录/正文/索引/旧DB拒读，late环境文件及符号链接拒读，必要元数据/owned DB可读，原fork/exec/write限制保持；未启动Codex或读取真实凭据|
|JS / worker|保留300/300基线，runtime/worker及27资源不变；仅UI静态process错误呈现一行变化，现有定向6/6及typecheck通过；未重跑未变全套及随包3项|
|生产构建|vue-tsc、Vite、locked offline arm64 release.app通过；交付无测试环境，验收副本仅数据路径/系统PATH；未签名公证|
|独立包核对|A独立读审da62e66固定源/diff及当前OS/Rust/build日志，并逐字节核当前native=target=验收副本，v3 guard/非空seed/新UI chunk/manifest实际随包；27资源/18源无漂移、31文件/3执行入口、无额外文件/目录/symlink、arm64/minOS15/system dylib、交付无测试环境；未运行程序/账号服务，阻塞0|
|真实接入|6次GUI inspect与1次startup-only诊断均未得到可保存的登录/模型核对结果；推理0。隔离修复已完成工程验证；Mac锁定，本人要求先完成工程，暂未启动新包实际核对|

## 当前执行边界

本人已接受核对后界面预选的可用模型，以及全局指令G1来源/摘要：d47a5d3c1b49f42f7c3f71f76efa0f38e50c76d723a68a282f701d3e83c1a2fc。实际来源路径只供本人界面审阅并存于私有记录，正文不写公开证据；返回来源增加或摘要变化即停，不代接受新来源。核对和保存许可包括必要既有登录读取、凭据续期与正常临时别名维护，不提取或复制token、不改HOME/CODEX_HOME或默认配置、不注销登录。

2026-11-24本人已回复“Mac锁定目前只影响界面验收，先继续完成工程验证”。工程验证已完成；暂不再尝试界面或重复请求解锁。后续解锁后先从旧副本设置退出Vesivo并确认退出，再打开上述history隔离验收副本，保留当前失败账本。按既有许可使用剩余5次核对/保存额度及至多3次固定Reply OK.测试，首次推理成功即停，无需重新申请时间窗口。成功只证明固定文本真实接入；真实动态工具往返和飞书三场景仍分别待验收。飞书、群/文档/日历、菜单与睡眠辅助继续等本人通知，不重复询问或执行，不合develop/main、不推送或发布。

详细脱敏记录见[evidence](../../evidence/phase3/codex-limited-acceptance.json)，完整目标见[真实验收计划](real-acceptance-plan.md)。
