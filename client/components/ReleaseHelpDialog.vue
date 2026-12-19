<script setup lang="ts">
import Modal from './Modal.vue';
import release from '../../config/release.json';
const selfSigned = release.distribution === 'self-signed-dmg';
defineProps<{ open: boolean }>();
defineEmits<{ 'update:open': [value: boolean] }>();
</script>

<template>
  <Modal :open="open" title="使用与恢复" :description="`Vesivo ${release.version} · build ${release.buildNumber} · Apple Silicon · 最低声明 macOS ${release.minimumSystemVersion}+`" @update:open="$emit('update:open', $event)">
    <details class="vs-storage-details" open><summary>安装与首次使用</summary><p>打开取得的 Vesivo DMG，将 Vesivo 拖到 Applications（应用程序），再从应用程序打开。连接组件由客户端管理，无需终端、Node、全局 CLI 或开发工具。安装前核对来源、最终摘要和证书指纹；若提示应用损坏、签名不符或产物被更改，停止使用。</p><p>先连接本人飞书，在官方页面确认账号和访问范围；再主动发现、选择会话，批准有限读取。配置模型、审阅会话委托并启用自主代理后，才按有效许可工作。首次启动不会自动读取所有消息或启用代理。</p><p>最低系统15.0是声明，macOS15尚未实测。实际兼容证据以随产物提供的系统/版本记录为准。</p></details>
    <details v-if="selfSigned" class="vs-storage-details"><summary>自签名、系统批准与证书核对</summary><p>本次分发采用 Vesivo 专用真实自签名证书，未经过 Apple 公证，不代表系统默认信任。核对产物后，系统仍可能要求你在「系统设置 → 隐私与安全性」中，仅对这一个 Vesivo 手动批准打开；由你决定，客户端不会代为批准。</p><p>不要移除下载隔离属性、关闭全局 Gatekeeper 或给证书添加全局信任。若组织策略不允许批准，保留限制；一般自签名提示不能用来解释签名损坏或摘要不符。</p><p>本版本预期证书：{{ release.signing.subject }}。SHA-256：<code style="overflow-wrap:anywhere">{{ release.signing.certificateSha256 }}</code></p><p>固定公钥标识用于核对，不能单独证明任意安装包已经通过实际签名、运行或安装验收。</p></details>
    <details class="vs-storage-details"><summary>飞书连接与组织审批</summary><p>在「管理连接」中，原生独立运行保护就绪后，同意为 Vesivo 准备自己的存储范围并首次连接。旧共享登录与配置不读取或迁入，本地任务、预算和 unknown 保留。只有本应用独立范围内的准备可以恢复，无需终端或 App Secret。</p><p>在新的非持久官方认证窗口确认账号与组织审批，不沿用普通浏览器 Cookie；不支持的跳转停止，不自动回退系统浏览器。取消仅停止本次专用引导，不操作宿主凭据或撤销官方服务端授权。权限不足时准确保留受限状态，不反复创建或重置 Secret。</p><p>飞书组件使用本应用受保护目录内的文件主密钥、加密凭据与软件 DPoP；目录 0700，秘密文件 0600，不使用宿主 Keychain/Secure Enclave 项。保护就绪不是官方登录已通过。</p></details>
    <details class="vs-storage-details"><summary>选择模型与上下文传输</summary><p>API 模式自行填写兼容的 API 地址、模型和密钥，不依赖 Codex；密钥由原生服务保存在本应用专用钥匙串；保存后的原密钥不会回读界面或传给随包连接组件。仅声明支持工具调用的非流式 OpenAI Chat Completions；不兼容时停止。</p><p>Codex 只复用受支持程序的代码，不复用宿主的配置、登录、AGENTS 或插件。先检测，再为 Vesivo 独立登录；登录完成后另行核对模型、原生提供的 builtin 独立规则 ID、版本和 SHA-256，明确同意再保存。独立 CODEX_HOME 的官方 file 登录保存在本应用自有目录（目录 0700、认证文件 0600），不是全部秘密都在 Keychain 或内存。</p><p>旧共享配置不能直接恢复；独立环境未就绪则不启动 SDK，不回退宿主凭据。重启后需重新核对。必要上下文仍发送到所选服务，本机接入不代表离线或免费。登录/保存不推理，固定测试另需成本同意，也不等于代理业务路径已通过。</p></details>
    <details class="vs-storage-details"><summary>委托、接管与预算</summary><p>发现会话、选择关注、批准读取、批准模型传输和外部动作是不同决定。在会话页审阅动作、期限、资料及披露名单、日历与参会人、预算后才授予委托。消息、资料和模型结果不能扩大授权。</p><p>顶栏「全局暂停」停止新动作；会话「我来处理」让你接管。已派发的外部操作无法因此保证撤回。结果为 unknown 时先在任务页「核对已有结果」，不要重复发送或创建邀请。</p><p>已报告 token、未知用量冻结和金额费用分开。Codex 的 token 设置是停止下一轮的阈值，单轮可能超过；用量不完整时保留冻结并等待你处理。暂停、修改策略和升级都不会退还已用额度或清空未知冻结。</p></details>
    <details class="vs-storage-details"><summary>菜单栏、睡眠与退出</summary><p>关闭窗口后仍留在菜单栏，可从菜单恢复窗口、暂停或退出。只有 Mac 唤醒且 Vesivo 运行时才工作，休眠期间暂停，没有云端全天代跑。唤醒后仍受原许可、期限、暂停和剩余额度约束。</p><p>需要完全停止时选择「退出 Vesivo」，等待应用结束。若提示 Codex 无法确认安全结束，本次运行会停用该接入；完全退出再打开后，按原许可重新核对。只关闭窗口不能解除该状态。</p></details>
    <details class="vs-storage-details"><summary>手动升级、备份与恢复</summary><p>先全局暂停并处理待核对结果，然后完全退出 Vesivo。用 Finder 的「前往文件夹」打开 ~/Library/Application Support/Vesivo，备份整个目录。它可能包含 Vesivo 自有 SDK 的文件登录和加密凭据，应按敏感资料保管；API 专用 Keychain 不在普通目录备份中。</p><p>打开新版本 DMG，将应用拖到 Applications，确认替换，再从应用程序打开。此版本手动升级，没有自动更新服务；不要迁入宿主凭据或开发测试数据。恢复后仍需重新核对接入、授权与冻结状态。</p><p>数据版本过新或升级失败时保留原应用和完整备份；若降级，完全退出后同时恢复与旧应用相配的升级前备份，不让旧程序直接打开不兼容的新库。通过 GUI 重新登录或核对，不导出明文密钥。</p></details>
    <details class="vs-storage-details"><summary>本机数据、卸载与彻底清除</summary><p>任务、消息、记忆和执行记录默认保存在 ~/Library/Application Support/Vesivo，不做云同步。移除 Applications 中的 Vesivo.app 保留本机数据和本应用自有登录；再次安装仍可能恢复。</p><p>「删除本机正文」保留防重放、游标、UUID 和 unknown 核对摘要。「清除本地配置」停止活动、删除 Vesivo 自有飞书/Codex 登录和配置，保留消息、账本及用量冻结；「彻底清除」还删除本机消息和账本等数据，unknown 核对依据丢失，仅留最小防重复请求记录。失败不表示成功。</p><p>「删除模型配置」保留 Vesivo 自有 Codex 登录；与彻底清除不同。所有清除仅处理本应用范围，不操作宿主凭据，不撤回已发送内容或撤销官方服务端授权，服务端撤权由本人处理。</p></details>
  </Modal>
</template>
