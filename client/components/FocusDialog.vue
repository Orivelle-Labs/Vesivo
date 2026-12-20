<script setup lang="ts">
import { savedModelName } from '../model-state';
import { computed, ref, watch } from 'vue';
import Modal from './Modal.vue';
import { useClientStore } from '../stores/client';

const props = defineProps<{ chatId?:string }>();
const emit = defineEmits<{ close:[]; saved:[chatId:string] }>();
const client = useClientStore();
const selected = ref(props.chatId ?? '');
const search = ref('');
const groups = computed(() => client.selectedChats.filter(c => c.chatType === 'group'));
const group = computed(() => groups.value.find(c => c.chatId === selected.value));
const rule = computed(() => client.snapshot?.agent.focus?.rules.find(r => r.chatId === selected.value));
const policy = computed(() => client.snapshot?.agent.policies.find(p => p.chatId === selected.value));
const model = computed(() => client.snapshot?.model);
const duration = ref('always'), date = ref(''), role = ref(''), instruction = ref(''), keywords = ref('');
const notify = ref(false), link = ref(false), consent = ref(false), removing = ref(false);
const until = () => duration.value === 'custom' ? Date.parse(date.value)
  : duration.value === 'always' ? null : Date.now() + Number(duration.value)*86400000;
const selectedKeywords = computed(() => [...new Set(keywords.value.split(/[，,\n]/).map(k=>k.trim()).filter(Boolean))]);
const blocked = computed(() => {
  const p=policy.value, c=group.value;
  if (!c) return '请选择一个已纳入收信范围的普通群。';
  if (!client.feishuReady || !client.modelReady || !model.value) return '请先连接飞书并配置模型。';
  if (!c.actions.read_context || c.paused || c.decision!=='allowed') return '请先在会话设置中恢复该群的收信权限。';
  if (p?.takenOver) return '你已接管此群，请先交回代理。';
  if (!p?.enabled || p.revoked || p.readBlocked || !p.modelConsent || p.modelFingerprint!==model.value.fingerprint)
    return '请先在概览开启代理，并核对该群的代理策略和模型。仅收集的群无法分析。';
  if (client.snapshot?.readGrants.find(g=>g.grantId===p.readGrantId)?.collectionPaused) return '请先恢复收信。';
  if (duration.value==='custom' && !(Date.parse(date.value)>client.now)) return '请选择未来的截止时间。';
  if (selectedKeywords.value.length>12 || selectedKeywords.value.some(k=>new TextEncoder().encode(k).length>80)) return '最多 12 个关键词，每个不超过 80 字节。';
  return '';
});
watch(selected, () => {
  const r=rule.value;
  duration.value=r?.until?'custom':'always';
  if (r?.until) {
    const d=new Date(r.until);
    date.value=new Date(d.getTime()-d.getTimezoneOffset()*60000).toISOString().slice(0,16);
  } else date.value='';
  instruction.value=r?.instruction ?? '';role.value=r?.role ?? '';keywords.value=r?.keywords.join('，') ?? '';
  notify.value=!!r?.notify;link.value=!!r?.link;consent.value=removing.value=false;
},{immediate:true});
watch([()=>client.snapshot?.connection.accountAlias,()=>model.value?.fingerprint,()=>rule.value?.ruleId],()=>{consent.value=false;});
async function save(){
  const chatId=selected.value;
  if (client.busy||!model.value||!consent.value||blocked.value)return;
  const result=await client.call('agent.focusSave',{chatId,until:until(),instruction:instruction.value.trim(),role:role.value.trim(),
    keywords:selectedKeywords.value,link:link.value,notify:notify.value,modelFingerprint:model.value.fingerprint,confirm:true});
  if(result){client.notify('已保存关注，从新的群消息开始。');emit('saved',chatId);emit('close');}
}
async function remove(){
  if(await client.call('agent.focusManage',{chatId:selected.value,action:'remove'})){
    client.notify('已取消关注。');emit('close');
  }
}
</script>
<template>
  <Modal :open="true" wide title="重点关注" description="只分析新消息，现有回复范围和发送方式保持不变。" @update:open="emit('close')">
    <form v-if="!removing" class="focus-form" @submit.prevent="save">
      <input v-if="!props.chatId && groups.length>12" v-model="search" type="search" class="vs-input" aria-label="筛选群聊" placeholder="按名称筛选群聊">
      <div class="focus-pair">
        <label class="vs-field">关注群
          <select v-model="selected" class="vs-input" :disabled="!!props.chatId" aria-label="关注群">
            <option value="" disabled>选择普通群</option>
            <option v-for="g of groups.filter(g=>g.chatId===selected || g.name.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()))" :key="g.chatId" :value="g.chatId">{{g.name}}{{g.muted?' · 免打扰':''}}</option>
          </select>
        </label>
        <label class="vs-field">关注期限
          <select v-model="duration" class="vs-input" aria-label="关注期限">
            <option value="always">持续关注</option><option value="1">24 小时</option><option value="7">7 天</option><option value="custom">指定截止时间</option>
          </select>
        </label>
      </div>
      <input v-if="duration==='custom'" v-model="date" type="datetime-local" aria-label="截止时间" class="vs-input" required>
      <label class="vs-field">关注要求
        <textarea v-model="instruction" class="vs-input" aria-label="关注要求" rows="3" maxlength="400" placeholder="例如，关注版本延期、上线风险和最终结论。留空由模型综合判断。"/>
      </label>
      <label class="vs-field">我在这个群的职责
        <input v-model="role" class="vs-input" aria-label="我的职责" maxlength="150" placeholder="例如，负责安全评审和发布审批">
      </label>
      <label class="vs-field">提前分析的关键词
        <input v-model="keywords" class="vs-input" aria-label="提前分析的关键词" maxlength="300" placeholder="多个词用逗号分隔。默认识别紧急、重大故障等线索">
      </label>
      <label class="vs-consent"><input v-model="notify" type="checkbox">紧急事项发送 macOS 通知，不显示群名和原文</label>
      <label class="vs-consent"><input v-model="link" type="checkbox">在本机关联同一事件编号，仅限同样开启此选项的群</label>
      <p v-if="blocked" class="vs-field-help">{{blocked}}</p>
      <label v-else class="vs-consent"><input v-model="consent" type="checkbox" required>
        <span>允许将该群新消息、必要上下文、职责、关注反馈和适用的已确认记忆交给任务模型「{{savedModelName(model,model?.models?.task)}}」分析，可能消耗额度。仅在代理运行时生效。{{rule?'保存会重置待分析批次并使原主动草稿失效。':''}}</span>
      </label>
      <p v-if="client.error" role="alert" class="vs-inline-notice">{{client.error}}</p>
      <div class="focus-buttons">
        <button v-if="rule" type="button" class="vs-text-action" @click="removing=true">取消关注</button>
        <button type="submit" class="vs-button vs-primary" :disabled="client.busy||!!blocked||!consent">保存关注</button>
      </div>
    </form>
    <div v-else class="focus-form">
      <p>取消关注「{{group?.name}}」并清除该群关注摘要、简报和反馈？已收消息和已加入的任务会保留。</p>
      <div class="focus-buttons"><button class="vs-button" @click="removing=false">返回</button><button class="vs-button vs-primary" :disabled="client.busy" @click="remove">确认取消关注</button></div>
    </div>
  </Modal>
</template>
<style scoped>
.focus-form {display:grid;gap:12px;font-size:13px;line-height:1.65;margin-top:15px}
.focus-pair {display:grid;grid-template-columns:minmax(0,1.5fr) minmax(0,1fr);gap:14px}
.focus-form .vs-field {min-width:0;display:grid;gap:5px;margin:0}
.focus-form .vs-input {min-width:0;width:100%;font:inherit}
.focus-form textarea {resize:vertical;min-height:76px}
.focus-buttons {display:flex;justify-content:flex-end;align-items:center;gap:14px}
.focus-form .vs-consent {font-size:12px;padding:0}
</style>
