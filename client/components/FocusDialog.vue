<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Modal from './Modal.vue';
import ChoiceMenu from './ChoiceMenu.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import Icon from './Icon.vue';
import Toggle from './Toggle.vue';
import { useClientStore } from '../stores/client';

const props = defineProps<{ chatId?:string }>();
const emit = defineEmits<{ close:[]; saved:[chatId:string] }>();
const client = useClientStore();
const busy = computed(() => client.busyFor('focus'));
const selected = ref(props.chatId ?? '');
const advanced = ref(false);
const groups = computed(() => client.selectedChats.filter(c => c.chatType === 'group'));
const groupOptions = computed(() => {
  const followed = new Set(client.snapshot?.agent.focus?.rules.map(r => r.chatId));
  return groups.value.map(g => ({
    value:g.chatId, label:g.name,
    detail:[g.muted && '免打扰', followed.has(g.chatId) && '已关注'].filter(Boolean).join(' · '),
  }));
});
const durations = [
  {value:'always', label:'持续关注'}, {value:'1', label:'24 小时'},
  {value:'7', label:'7 天'}, {value:'custom', label:'指定截止时间'},
];
const group = computed(() => groups.value.find(c => c.chatId === selected.value));
const rule = computed(() => client.snapshot?.agent.focus?.rules.find(r => r.chatId === selected.value));
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === selected.value));
const model = computed(() => client.snapshot?.model);
const duration = ref('always'), date = ref(''), role = ref(''), instruction = ref('');
const notify = ref(false), link = ref(false), removing = ref(false);
function localDate(ms: number) {
  return new Date(ms - new Date(ms).getTimezoneOffset()*60000).toISOString().slice(0,16);
}
function until() {
  if (duration.value==='always') return null;
  if (duration.value!=='custom') return Date.now() + Number(duration.value)*86400000;
  // A previously saved deadline can include seconds which the editor omits.
  const saved = rule.value?.until;
  return saved && date.value===localDate(saved) ? saved : Date.parse(date.value);
}
const extras = computed(() => [
  role.value.trim() && '已填职责',
  notify.value && '紧急提醒', link.value && '其他群的相关消息',
].filter(Boolean).join(' · '));
const blocked = computed(() => {
  const p=policy.value, c=group.value;
  if (!client.feishuReady || !client.modelReady || !model.value) return '请先连接飞书并配置模型。';
  if (!groups.value.length) return '暂无可选群聊，请先在会话设置中添加群聊。';
  if (!c) return '请选择一个已纳入收信范围的群聊。';
  if (!c.actions.read_context || c.paused || c.decision!=='allowed' || (c.expiresAtMs!==null && c.expiresAtMs<=client.now))
    return '请先在会话设置中恢复该群的收信权限。';
  if (!p?.enabled || p.revoked || p.readBlocked || !p.modelConsent || p.modelFingerprint!==model.value.fingerprint)
    return '请先在概览开启代理，并核对该群的代理策略和模型。仅收集的群无法分析。';
  const grant=client.snapshot?.readGrants.find(g=>g.grantId===p.readGrantId);
  if (!grant || grant.decision!=='allowed' || !grant.chatIds.includes(c.chatId) ||
      (grant.expiresAtMs!==null && grant.expiresAtMs<=client.now) || (p.expiresAtMs!==null && p.expiresAtMs<=client.now))
    return '请核对该群的收信期限和代理权限。';
  if (grant.collectionPaused) return '请先恢复收信。';
  if (duration.value==='custom' && !((until()??0)>client.now)) return '请选择未来的截止时间。';
  return '';
});
watch([selected, () => rule.value?.ruleId], (_, [previousGroup]) => {
  const r=rule.value;
  removing.value=false;
  // The user can fill in the form before picking their first group. Never
  // carry that group's settings over to a different group.
  if (!previousGroup && !r) return;
  duration.value=r?.until?'custom':'always';
  date.value=r?.until ? localDate(r.until) : '';
  instruction.value=r?.instruction ?? '';role.value=r?.role ?? '';
  notify.value=!!r?.notify;link.value=!!r?.link;advanced.value=false;
},{immediate:true});
async function save(){
  const chatId=selected.value;
  if (busy.value||!model.value||blocked.value)return;
  const result=await client.call('agent.focusSave',{chatId,until:until(),instruction:instruction.value.trim(),role:role.value.trim(),
    link:link.value,notify:notify.value,modelFingerprint:model.value.fingerprint});
  if(result){client.notify('已保存关注，从新的群消息开始。');emit('saved',chatId);emit('close');}
}
async function remove(){
  if(busy.value||!removing.value||!rule.value)return;
  if(await client.call('agent.focusManage',{chatId:selected.value,action:'remove'})){
    client.notify('已取消关注。');emit('close');
  }
}
</script>
<template>
  <Modal surface :open="true" :title="removing?'取消关注':'重点关注'" @update:open="emit('close')">
    <form class="focus-form" @submit.prevent="!removing && save()">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion">
        <h2 aria-hidden="true">{{removing?'取消关注？':'重点关注'}}</h2>
        <button type="button" class="cross" aria-label="关闭" @click="emit('close')"><Icon name="x"/></button>
      </header>
      <template v-if="!removing">
        <div class="focus-fields">
          <p class="intro">{{policy?.takenOver && !policy.autoUntil ? '你来回复，青雀继续关注群里的重要进展。保存关注不会恢复代理回复。' : '留意群里的重要进展，即使没人 @ 你。回复设置保持不变。'}}</p>
          <div class="focus-pair">
            <div class="focus-field">
              <label v-if="!props.chatId" for="focus-chat">关注群</label>
              <span v-else>关注群</span>
              <ChoiceMenu v-if="!props.chatId" id="focus-chat" v-model="selected" label="关注群" placeholder="选择群聊"
                search="搜索群聊" icon="messages" :options="groupOptions" :disabled="busy || !groups.length"/>
              <div v-else class="fixed-group">
                <ConversationAvatar :seed="props.chatId" group :size="30"/>
                <strong :title="group?.name">{{group?.name || '该群暂不可用'}}</strong>
                <small v-if="group?.muted">免打扰</small>
              </div>
            </div>
            <div class="focus-field">
              <label for="focus-duration">关注期限</label>
              <ChoiceMenu id="focus-duration" v-model="duration" label="关注期限" :options="durations"/>
            </div>
          </div>
          <label v-if="duration==='custom'" class="focus-field">截止时间
            <input v-model="date" type="datetime-local" aria-label="截止时间" class="focus-input" required>
          </label>
          <label class="focus-field">
            <span>关注要求 <small>选填</small></span>
            <textarea v-model="instruction" class="focus-input" aria-label="关注要求" rows="2" maxlength="400"
              placeholder="例如，留意上线延期和风险。留空时自动筛选重要进展。"/>
          </label>
          <div class="focus-extras">
            <button type="button" class="disclosure" :aria-expanded="advanced" aria-label="更多设置" @click="advanced=!advanced">
              <Icon name="sliders"/>更多设置
              <small v-if="!advanced" :title="extras">{{extras || '我的职责、紧急提醒、其他群的相关消息'}}</small>
              <Icon name="down"/>
            </button>
            <div v-if="advanced" class="advanced">
              <label class="focus-field">我的职责
                <input v-model="role" class="focus-input" aria-label="我的职责" maxlength="150" placeholder="例如，发布负责人">
              </label>
              <div class="switchrow">
                <span>有紧急进展时通知我<small id="focus-notify-hint">{{ client.isWindows ? '青雀将事项标为「紧急」时，通过 Windows 发送提醒。请先允许 Vesivo 显示通知。' : '青雀将事项标为「紧急」时，macOS 会提醒你。' }}</small></span>
                <Toggle v-model="notify" label="有紧急进展时通知我" aria-describedby="focus-notify-hint"/>
              </div>
              <div class="switchrow">
                <span>查看其他群的相关消息<small id="focus-link-hint">例如，发布群和运维群都提到了工单 INC-426。<br>两个群都开启后，点「相关群」可查看另一群的原文，不会转发消息。</small></span>
                <Toggle v-model="link" label="查看其他群的相关消息" aria-describedby="focus-link-hint"/>
              </div>
            </div>
          </div>
          <p v-if="blocked && (selected || !groups.length || !client.canRunAgent)" class="focus-notice" role="status">{{blocked}}</p>
          <p v-if="rule" class="focus-notice">保存会清空待分析批次，并使原有的主动回复草稿失效。</p>
          <p v-if="client.error" class="focus-notice" role="alert">{{client.error}}</p>
        </div>
        <footer class="actions">
          <button v-if="rule" type="button" class="text danger" :disabled="busy" @click="removing=true">取消关注</button>
          <span class="push"/>
          <button type="button" class="btn" @click="emit('close')">取消</button>
          <button type="submit" class="btn primary" :disabled="busy || !!blocked">保存关注</button>
        </footer>
      </template>
      <template v-else>
        <div class="focus-fields">
          <p>确认取消关注「{{group?.name}}」？该群的关注摘要、简报和反馈将被清除，已收消息和已加入的任务会保留。</p>
          <p v-if="client.error" class="focus-notice" role="alert">{{client.error}}</p>
        </div>
        <footer class="actions">
          <button type="button" class="btn" @click="removing=false">返回</button>
          <button type="button" class="btn danger fill" :disabled="busy" @click="remove">确认取消关注</button>
        </footer>
      </template>
    </form>
  </Modal>
</template>

<style scoped>
.focus-form {display:flex;flex-direction:column;max-height:calc(100dvh - 36px);font-size:13.5px}
#vesivo-ui .focus-form .dlg-title {flex:none;padding-bottom:7px}
.focus-form .actions {flex:none}
.focus-fields {display:grid;grid-template-columns:minmax(0,1fr);grid-auto-rows:max-content;gap:16px;padding:0 25px 20px;overflow-wrap:anywhere;overflow-y:auto;scrollbar-width:thin;scroll-padding-block:6px}
.focus-form .intro {font-size:13px}
.focus-pair {display:grid;grid-template-columns:minmax(0,1fr) 148px;gap:14px}
.focus-field {display:grid;grid-template-columns:minmax(0,1fr);gap:6px;align-content:start;font-weight:500}
.focus-field small {margin-left:4px;font-weight:400}
.fixed-group {display:flex;align-items:center;gap:8px;min-height:39px}
.fixed-group strong,.disclosure small {overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
.fixed-group small {flex:none}
#vesivo-ui .focus-form .focus-input {width:100%;min-width:0;border:1px solid var(--border);border-radius:9px;background:var(--paper);color:var(--ink);padding:8px 11px;font:inherit;font-weight:400;line-height:1.55;box-shadow:0 1px 2px #12325204}
#vesivo-ui .focus-form .focus-input:focus {outline:none;border-color:var(--focus);box-shadow:0 0 0 3px #628dbc23}
.focus-input::placeholder {color:var(--muted)}
.focus-form textarea {resize:vertical;min-height:74px}
.focus-extras {border-block:var(--rule)}
#vesivo-ui .focus-form .disclosure {justify-content:flex-start;width:100%;min-height:44px;color:var(--sub);font-size:13px;font-weight:500}
#vesivo-ui .focus-form .disclosure:hover {color:var(--blue)}
.disclosure small {margin-left:auto;font-weight:400}
.disclosure[aria-expanded=true] .ic:last-child {margin-left:auto;transform:rotate(180deg)}
.advanced {display:grid;gap:14px;padding:2px 0 16px}
#vesivo-ui .advanced .switchrow {padding:0;border:none;gap:14px}
.switchrow small {display:block;margin-top:2px;line-height:1.55}
#vesivo-ui .focus-form .focus-notice {font-size:12.5px;color:var(--vs-amber)}
#vesivo-ui .focus-form [role=alert] {color:var(--red)}
@media(max-height:780px) {
  #vesivo-ui .focus-form .dlg-title {padding-top:15px}
  #vesivo-ui .focus-form .actions {padding-block:12px}
  .focus-fields {gap:8px;padding-bottom:10px}
  .focus-field {gap:4px}
  .focus-form textarea {min-height:60px}
  .advanced {gap:8px;padding-bottom:8px}
  .switchrow span {display:flex;align-items:baseline;flex-wrap:wrap;gap:0 8px}
  .switchrow small {margin:0}
  #vesivo-ui .focus-form .disclosure {min-height:38px}
}
@media(max-width:490px) {
  .focus-pair {grid-template-columns:minmax(0,1fr)}
  .disclosure small {max-width:53%}
}
</style>
