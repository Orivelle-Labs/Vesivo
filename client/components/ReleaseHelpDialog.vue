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
    <details class="vs-storage-details"><summary>飞书连接与组织审批</summary><p>在「管理连接」中允许本机凭据存储，然后选择首次连接；以前连接过可选择恢复。无需手工填写或保管 App Secret。确认和组织审批由你在官方页面完成，Vesivo 不会代为同意或绕过限制。</p><p>取消只停止本机引导，不代表撤销飞书授权。网络失败或本机保存未完成时，保留现有配置并恢复本次连接；不要反复创建或重置 Secret。部分能力未获准时，已成立的本人登录继续保留；补充能力需另外选择和确认。</p></details>
    <details class="vs-storage-details"><summary>选择模型与上下文传输</summary><p>API 模式自行填写兼容的 API 地址、模型和密钥，不依赖 Codex；密钥由原生服务保存在本应用专用钥匙串；保存后的原密钥不会回读到界面，也不传给随包连接组件。仅声明支持带工具调用的非流式 OpenAI Chat Completions 协议；服务不兼容时会停止。</p><p>本机 Codex 是可选方式：仅支持经过核对的特定安装、版本和配置。先检测，再明确同意核对已有 ChatGPT 登录、模型与本机指令来源，审阅后保存；重启后需要重新核对。检测失败时可由你选择 API，不会偷偷切换计费方式。</p><p>必要会话和资料上下文会发送到你选择的模型服务。本机 Codex 不代表离线或免费。保存不推理，固定测试另需同意；固定测试成功不等于代理的业务工具路径已通过。</p></details>
    <details class="vs-storage-details"><summary>委托、接管与预算</summary><p>发现会话、选择关注、批准读取、批准模型传输和外部动作是不同决定。在会话页审阅动作、期限、资料及披露名单、日历与参会人、预算后才授予委托。消息、资料和模型结果不能扩大授权。</p><p>顶栏「全局暂停」停止新动作；会话「我来处理」让你接管。已派发的外部操作无法因此保证撤回。结果为 unknown 时先在任务页「核对已有结果」，不要重复发送或创建邀请。</p><p>已报告 token、未知用量冻结和金额费用分开。Codex 的 token 设置是停止下一轮的阈值，单轮可能超过；用量不完整时保留冻结并等待你处理。暂停、修改策略和升级都不会退还已用额度或清空未知冻结。</p></details>
    <details class="vs-storage-details"><summary>菜单栏、睡眠与退出</summary><p>关闭窗口后仍留在菜单栏，可从菜单恢复窗口、暂停或退出。只有 Mac 唤醒且 Vesivo 运行时才工作，休眠期间暂停，没有云端全天代跑。唤醒后仍受原许可、期限、暂停和剩余额度约束。</p><p>需要完全停止时选择「退出 Vesivo」，等待应用结束。若提示 Codex 无法确认安全结束，本次运行会停用该接入；完全退出再打开后，按原许可重新核对。只关闭窗口不能解除该状态。</p></details>
    <details class="vs-storage-details"><summary>手动升级、备份与恢复</summary><p>先全局暂停并处理待核对结果，然后完全退出 Vesivo。用 Finder 的「前往文件夹」打开 ~/Library/Application Support/Vesivo，保留整个目录的备份；应用专用钥匙串和官方共享登录不包含在该目录备份中。</p><p>打开新版本 DMG，将应用拖到 Applications，确认替换旧 Vesivo，再从应用程序打开。此版本采用手动覆盖升级，没有自动更新服务；同一默认数据位置下继续使用原数据。不要复制开发测试数据到默认位置。</p><p>升级失败或提示数据版本过新时停止操作，保留原应用和完整数据备份；改用支持该数据版本的版本。若确需降级，只能在完全退出后同时恢复与旧版本相配的完整升级前备份，不让旧程序直接打开不兼容的新库。凭据不可用时通过 GUI 重新核对或授权，不导出明文密钥。</p></details>
    <details class="vs-storage-details"><summary>本机数据、卸载与彻底清除</summary><p>任务、消息、记忆和执行记录默认保存在 ~/Library/Application Support/Vesivo，不做云同步。移除 Applications 中的 Vesivo.app 会保留本机数据和凭据；再次安装仍可能恢复这些数据。</p><p>「删除本机正文」会先暂停，清除相关正文和副本，保留防重放、游标、UUID、unknown 核对所需摘要。「彻底清除」还会删除本应用配置、凭据和账本，unknown 的核对依据也会丢失，不能恢复；失败时先查看提示，不重复确认成功。</p><p>这些操作不撤回已发送内容，不注销或撤销官方飞书/Codex 共享登录。若需服务端撤权，请本人到相应官方服务管理。</p></details>
  </Modal>
</template>
