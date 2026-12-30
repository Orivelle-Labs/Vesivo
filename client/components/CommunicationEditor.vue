<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { Chat, CommunicationDetails, CommunicationMember } from '../../shared/ipc';
import { addressChoices, communicationChange, communicationSample, defaultProfile, familiarity,
  profileIssue, roles, scenes, styles, validAddress } from '../communication';
import { useClientStore } from '../stores/client';
import ChoiceMenu from './ChoiceMenu.vue';
import ConversationAvatar from './ConversationAvatar.vue';
import Icon from './Icon.vue';

const props=defineProps<{chat:Chat}>();
const emit=defineEmits<{close:[]}>();
const client=useClientStore();
const original=shallowRef<CommunicationDetails & {communicationBinding?:string}>();
const profile=ref(defaultProfile()), members=ref<CommunicationMember[]>([]);
const scene=ref('跟进进度'), previewKey=ref(''), query=ref('');
const loading=ref(false), saving=ref(false), error=ref('');
const busy=computed(()=>saving.value || client.busyFor('policies',{chatId:props.chat.chatId}));
const group=computed(()=>props.chat.chatType==='group');
const choices=computed(()=>addressChoices(props.chat.name));
const limit=ref(40);
watch(query,()=>{ limit.value=40; });
const filtered=computed(()=>{
  const term=query.value.trim().toLocaleLowerCase();
  // Keep the focused row mounted while editing a previously matched name.
  return term?members.value.filter((m,i)=>[m.name,m.alias,original.value?.members?.[i]?.alias]
    .some(x=>x?.toLocaleLowerCase().includes(term))):members.value;
});
const member=computed(()=>filtered.value.find(m=>m.key===previewKey.value) ?? filtered.value[0]);
const names=computed(()=>{
  const counts=new Map<string,number>();
  for (const {name} of members.value) counts.set(name,(counts.get(name) ?? 0)+1);
  return counts;
});
function memberName(m:CommunicationMember) {
  return names.value.get(m.name)!>1 ? m.name+' · '+m.key.slice(-6) : m.name;
}
const change=computed(()=>original.value && communicationChange(original.value,profile.value,members.value));
const issue=computed(()=>{
  if (!group.value) return profileIssue(profile.value);
  const invalid=members.value.find(m=>m.alias.trim() && !validAddress(m.alias.trim()));
  if (invalid) return memberName(invalid)+'的称呼请用 18 字以内的称谓，不要加逗号或问候语。';
  if (change.value && new TextEncoder().encode(JSON.stringify(change.value)).length>60*1024)
    return '本次修改的成员过多，请分批保存。';
  return '';
});
const sample=computed(()=>{
  if (!group.value) return communicationSample(profile.value,scene.value);
  const alias=member.value?.alias.trim();
  return ['测试环境已经恢复了。',(alias?alias+'，':'')+'那登录问题现在能复测了吗？'];
});
const aliasMenu=ref<HTMLElement>(), caret=ref<HTMLButtonElement>(), choosing=ref(false);
function outside(event:Event) {
  if (!aliasMenu.value?.contains(event.target as Node)) choosing.value=false;
}
function escape(event:KeyboardEvent) {
  if (event.key==='Escape' && !event.isComposing) {
    event.preventDefault(); event.stopPropagation(); choosing.value=false; caret.value?.focus();
  }
}
watch(choosing,(open,_,cleanup)=>{
  if (!open) return;
  document.addEventListener('pointerdown',outside,true);
  document.addEventListener('focusin',outside,true);
  window.addEventListener('keydown',escape,true);
  cleanup(()=>{
    document.removeEventListener('pointerdown',outside,true);
    document.removeEventListener('focusin',outside,true);
    window.removeEventListener('keydown',escape,true);
  });
});
function setAlias(alias:string,never=false) {
  profile.value.alias=alias;
  profile.value.never=never;
  choosing.value=false;
}
function reset() {
  profile.value=defaultProfile();
  members.value=members.value.map(m=>({...m,alias:''}));
  choosing.value=false;
  query.value='';
}

// Keep drafts private to this editor. Permission, account and chat changes
// invalidate pending reads before they can populate another person's form.
let generation=0;
async function load() {
  const current=++generation, {chatId,communicationBinding}=props.chat;
  const active=()=>current===generation && props.chat.chatId===chatId
    && props.chat.communicationBinding===communicationBinding && client.canEditCommunication(props.chat);
  original.value=undefined;
  loading.value=true;
  saving.value=false;
  error.value='';
  choosing.value=false;
  members.value=[];
  profile.value=defaultProfile();
  query.value='';
  previewKey.value='';
  const options={isCurrent:active,onCommunicationError:(message:string)=>{ if (active()) error.value=message; }};
  const revision=client.snapshot?.revision;
  let data=await client.call('communication.get',{chatId},options);
  if (active() && !data && !error.value && revision!==client.snapshot?.revision)
    data=await client.call('communication.get',{chatId},options);
  if (!active()) return;
  loading.value=false;
  const result=data as CommunicationDetails | undefined;
  if (!result || result.chatId!==chatId || !result.version || (group.value?!Array.isArray(result.members):!result.profile)) {
    if (!error.value) error.value='会话已更新，请重新加载。';
    return;
  }
  original.value={...result,communicationBinding};
  if (group.value) members.value=result.members!.map(m=>({...m}));
  else profile.value={...result.profile!};
  scene.value=['老板','直属上级','其他上级'].includes(profile.value.role)?'请假':'跟进进度';
}
const groupScope=computed(()=>!group.value?'':JSON.stringify(client.snapshot?.readGrants
  .filter(g=>g.chatIds.includes(props.chat.chatId))
  .map(g=>[g.grantId,g.revision,g.decision,g.collectionPaused,g.expiresAtMs!=null && g.expiresAtMs<=client.now])));
watch([()=>props.chat.chatId,()=>props.chat.communicationBinding,()=>props.chat.permissionRevision,groupScope,()=>client.snapshot?.data.bodyCount],
  ([id,binding,version,grants,count],[oldId,oldBinding,oldVersion,oldGrants,oldCount])=>{
    if (id!==oldId || binding!==oldBinding || version!==oldVersion || grants!==oldGrants
        || (group.value && (count??0)<(oldCount??0))) void load();
  },{immediate:true});
onBeforeUnmount(()=>{ generation++; });
async function save() {
  const current=generation, opened=original.value;
  if (!opened || busy.value || issue.value) return;
  const active=()=>generation===current && opened.chatId===props.chat.chatId
    && opened.communicationBinding===props.chat.communicationBinding && client.canEditCommunication(props.chat);
  if (!active()) return;
  const request=change.value;
  if (!request) { emit('close'); return; }
  saving.value=true;
  error.value='';
  const result=await client.call('communication.save',request,{
    stillEditing:active, onCommunicationError:message=>{ if (active()) error.value=message; },
  });
  if (!active()) return;
  saving.value=false;
  if (result) {
    client.notify('沟通偏好已保存。');
    emit('close');
  } else if (!error.value) error.value='未能保存沟通偏好，请重新加载后核对。';
}
</script>

<template>
  <div class="conf-body communication-editor" :aria-busy="loading || saving">
    <p v-if="loading" class="empty" role="status">正在加载沟通偏好…</p>
    <template v-else-if="original">
      <div v-if="!group" class="contact-fields" :inert="saving">
        <div ref="aliasMenu" class="contact-field">
          <div class="contact-caption">
            <label for="contact-alias">日常称呼</label>
            <button v-if="profile.alias || profile.never" class="contact-link" @click="setAlias('')">清除</button>
          </div>
          <div class="contact-combo">
            <input id="contact-alias" :value="profile.never?'':profile.alias" maxlength="18" autocomplete="off"
              :placeholder="profile.never?'始终省略称呼':'留空时直接说事'" @focus="choosing=false"
              @input="setAlias(($event.target as HTMLInputElement).value)">
            <button ref="caret" aria-label="选择常用称呼" :aria-expanded="choosing" @click="choosing=!choosing"><Icon name="down"/></button>
          </div>
          <div v-if="choosing" class="contact-menu" role="group" aria-label="常用称呼">
            <small>选择称呼或直接输入</small>
            <div class="contact-choices">
              <button v-for="item in choices" :key="item" :aria-pressed="item===profile.alias"
                @click="setAlias(item);caret?.focus()">{{item}}</button>
            </div>
            <button class="contact-never" :aria-pressed="profile.never" @click="setAlias('',true);caret?.focus()">
              <Icon v-if="profile.never" name="check"/>始终省略称呼
            </button>
          </div>
        </div>
        <div class="contact-field">
          <span>人称习惯</span>
          <div class="seg contact-pronouns" role="group" aria-label="人称习惯">
            <button v-for="p in ['自然','你','您']" :key="p" :aria-pressed="profile.pron===p"
              :class="{selected:profile.pron===p}" @click="profile.pron=p">{{p}}</button>
          </div>
        </div>
        <div class="contact-field"><label for="contact-role">与我的关系</label>
          <ChoiceMenu id="contact-role" v-model="profile.role" label="与我的关系" :options="roles"/>
        </div>
        <div class="contact-field"><label for="contact-familiar">熟悉程度</label>
          <ChoiceMenu id="contact-familiar" v-model="profile.familiar" label="熟悉程度" :options="familiarity"/>
        </div>
        <div v-if="profile.role==='自定义'" class="contact-field contact-full"><label for="contact-custom">自定义关系</label>
          <input id="contact-custom" v-model="profile.customrole" class="contact-control" maxlength="18" placeholder="例如项目导师" autocomplete="off">
        </div>
        <div class="contact-field"><label for="contact-style">沟通风格</label>
          <ChoiceMenu id="contact-style" v-model="profile.style" label="沟通风格" :options="styles"/>
        </div>
        <div class="contact-field"><label for="contact-extra">补充偏好 <small>选填</small></label>
          <input id="contact-extra" v-model="profile.extra" class="contact-control" maxlength="120" autocomplete="off" placeholder="例如少用客套话">
        </div>
      </div>
      <template v-else>
        <div class="contact-group-intro"><b>群内称呼</b>
          <small>只对本群生效。未设置时省略称呼，不沿用私聊昵称。</small>
          <input v-if="members.length>8" v-model="query" class="contact-control" aria-label="搜索群成员或称呼" placeholder="搜索群成员或称呼">
        </div>
        <div v-if="filtered.length" class="contact-members" :inert="saving">
          <div v-for="m in filtered.slice(0,limit)" :key="m.key" class="contact-member">
            <ConversationAvatar :seed="m.key" :size="30"/>
            <b class="ellipsis" :title="memberName(m)">{{memberName(m)}}</b>
            <input v-model="m.alias" class="contact-control" :aria-label="memberName(m)+'的群内称呼'"
              placeholder="省略称呼" maxlength="18" autocomplete="off" @focus="previewKey=m.key">
            <button class="contact-link" :aria-pressed="member?.key===m.key" @click="previewKey=m.key">{{member?.key===m.key?'预览中':'预览'}}</button>
          </div>
          <button v-if="filtered.length>limit" class="plain" @click="limit+=40">显示更多成员</button>
        </div>
        <p v-else class="empty">{{members.length?'未找到匹配的群成员':'获准读取的群消息中暂时没有可核对的成员。'}}</p>
      </template>
      <div v-if="!group || member" class="contact-example" :class="{'group-example':group}">
        <div class="contact-bar">
          <b title="本地示例，实际措辞会结合会话上下文"><Icon name="wand"/>效果预览</b>
          <small v-if="group && member" class="ellipsis">回复{{memberName(member)}}</small>
          <ChoiceMenu v-else v-model="scene" class="contact-scene" label="预览场景" :options="scenes"/>
        </div>
        <div class="contact-history" aria-live="polite">
          <div v-for="(line,index) in sample" :key="index" class="msg" :class="{mine:group?index===1:index!==1}">
            <ConversationAvatar :seed="group?(index===1?'owner':member.key):(index===1?chat.chatId:'owner')" :size="28"/>
            <div class="bubble">{{line}}</div>
          </div>
        </div>
      </div>
    </template>
  </div>
  <footer class="actions contact-actions">
    <button v-if="error" class="contact-link" :disabled="loading || busy" @click="load"><Icon name="refresh"/>重新加载</button>
    <button v-else class="plain" :disabled="!original || busy || (group && !members.length)" @click="reset"><Icon name="undo"/>恢复默认</button>
    <span v-if="error || issue" class="vs-field-help" role="alert">{{error || issue}}</span>
    <span v-else class="spacer"></span>
    <button class="btn" :disabled="saving" @click="emit('close')">取消</button>
    <button class="primary" :disabled="!original || busy || !!issue || (group && !members.length)" @click="save">{{saving?'保存中…':'保存'}}</button>
  </footer>
</template>
