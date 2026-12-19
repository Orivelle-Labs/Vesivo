<script setup lang="ts">
import Modal from './Modal.vue';
import release from '../../config/release.json';
const selfSigned = release.distribution === 'self-signed-dmg';
defineProps<{ open: boolean }>();
defineEmits<{ 'update:open': [value: boolean] }>();
</script>

<template>
  <Modal :open="open" title="使用与恢复" :description="`Vesivo ${release.version} · build ${release.buildNumber} · Apple Silicon · 最低声明 macOS ${release.minimumSystemVersion}+`" @update:open="$emit('update:open', $event)">
    <details class="vs-storage-details" open>
      <summary>安装与首次使用</summary>
      <p>核对来源、摘要和证书指纹。应用损坏或核对不符时，请停止安装。</p>
      <p>打开 DMG，将 Vesivo 拖入「应用程序」后打开。macOS 15 尚未实测。</p>
      <p>在「会话」设置全局读取和自动执行策略。特殊会话可单独设置或排除。启用代理前请连接模型。</p>
    </details>
    <details v-if="selfSigned" class="vs-storage-details">
      <summary>自签名与证书</summary>
      <p>本版自签名，未经 Apple 公证，系统可能不信任。请与可信来源核对以下证书和 SHA-256 指纹。</p>
      <p>{{ release.signing.subject }}<br><code style="overflow-wrap:anywhere">{{ release.signing.certificateSha256 }}</code></p>
      <p>核对无误且组织允许时，可在「系统设置 → 隐私与安全性」仅批准打开 Vesivo。</p>
      <p>不要移除下载隔离属性、关闭 Gatekeeper 或全局信任证书。</p>
    </details>
    <details class="vs-storage-details">
      <summary>飞书连接与组织审批</summary>
      <p>在「管理连接」同意独立存储，再选择「首次连接并授权」。旧共享登录和配置不会迁入，任务、预算及待核对记录保留。</p>
      <p>在认证窗口确认账号、权限和组织审批。窗口不沿用普通浏览器 Cookie。取消引导不会撤销飞书授权。</p>
      <p>已有配置但尚未登录，选「授权飞书账号」。已有登录，选「恢复登录」。请勿重复创建配置或重置密钥。</p>
      <details>
        <summary>凭据存储</summary>
        <p>飞书使用文件主密钥、加密凭据和软件 DPoP，不使用宿主 Keychain/Secure Enclave 项。目录权限 0700，凭据文件权限 0600。</p>
      </details>
    </details>
    <details class="vs-storage-details">
      <summary>选择模型与上下文传输</summary>
      <p>API 和本机 Codex 都会把必要内容发送给所选服务。核对和保存不会调用模型。测试需另行同意，可能产生费用或消耗订阅额度。</p>
      <p>API 需支持非流式 OpenAI Chat Completions 和工具调用。填写地址、模型和密钥，密钥存入专用钥匙串。</p>
      <p>使用 Codex 时，先检测程序并核对账号和模型，再核对独立规则的来源、版本和摘要后保存。重启后需重新核对，登录过期请先在原程序续期。</p>
      <details>
        <summary>Codex 登录与隔离</summary>
        <p>Codex 只读复用本机已有鉴权，配置、指令、插件和运行目录独立管理。隔离 SDK 仅在内存中使用访问令牌，不复制整份宿主鉴权文件，不使用宿主刷新令牌或代为续期。</p>
      </details>
    </details>
    <details class="vs-storage-details">
      <summary>委托、接管与预算</summary>
      <p>会话默认显示新动态，可搜索或排除已有会话。回复与跟进逐条确认，修改稿可在发送核验后复盘。请核对资料接收人、日历、参会人、期限和预算。</p>
      <p>「暂停处理」保留收信。「全部停止」同时暂停收信。「我来处理」只接管当前会话。已发出的操作可能无法撤回。结果未知时先「核对已有结果」，避免重复发送或邀请。</p>
      <p>Codex 达到 token 阈值后停止下一轮，单轮可能超出。用量不明时额度继续冻结。暂停、修改策略或升级不会重置用量或解除冻结。</p>
    </details>
    <details class="vs-storage-details">
      <summary>菜单栏、睡眠与退出</summary>
      <p>关窗后 Vesivo 留在菜单栏，可重新打开、暂停或退出。Mac 休眠时暂停，唤醒后仍按原授权和剩余额度运行。</p>
      <p>若无法确认 Codex 已安全结束，请选择「退出 Vesivo」，等应用完全退出后再打开并核对连接。</p>
    </details>
    <details class="vs-storage-details">
      <summary>手动升级、备份与恢复</summary>
      <p>先全部停止，核对待处理结果并退出 Vesivo。保留旧版应用，在访达中备份整个 <code>~/Library/Application Support/Vesivo</code> 目录。</p>
      <p>备份含登录信息和加密凭据，请妥善保管。API 钥匙串需另行管理。</p>
      <p>打开新版 DMG，替换「应用程序」中的 Vesivo。升级后重新核对连接、权限和冻结额度。</p>
      <p>升级失败时保留完整备份。回退前先退出，同时恢复旧版应用和匹配的备份。请勿用旧版打开新版数据库。</p>
    </details>
    <details class="vs-storage-details">
      <summary>本机数据、卸载与彻底清除</summary>
      <p>卸载会保留本机数据和登录信息。要删除数据，请先在设置中清除。</p>
      <p>「删除本机正文」保留去重记录、读取进度和核对摘要。</p>
      <p>「清除本地配置」会停止活动，删除 Vesivo 自有飞书登录、Codex 隔离目录和配置，保留消息、账本与冻结额度。</p>
      <p>「彻底清除」还会永久删除消息、账本和待核对依据，仅保留最少的防重复记录。</p>
      <p>清除仅限 Vesivo，不改动其他应用的凭据。本机 Codex 鉴权始终只读。已发内容和服务端授权需到对应平台处理。</p>
    </details>
  </Modal>
</template>
