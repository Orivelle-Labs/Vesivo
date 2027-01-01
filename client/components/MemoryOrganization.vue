<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue';
import type { AgentMemory } from '../../shared/agent';
import type { MethodMap } from '../../shared/ipc';
import { dateLabel, withinTextLimit } from '../agent';
import { knowledgeText, memoryText, memorySourceLabel, scopeLabel, suggestionKind, suggestionKinds, type SuggestionPair } from '../memory';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import Modal from './Modal.vue';
import MemoryTypeTag from './MemoryTypeTag.vue';

const props = defineProps<{ pairs:SuggestionPair[]; ready:boolean }>();
const emit = defineEmits<{ close:[] }>();
const client = useClientStore();
const busy = computed(() => client.busyFor('memory'));
const groups = computed(() => !props.ready ? [] : suggestionKinds.map(kind => ({
  ...kind, items:props.pairs.filter(pair => suggestionKind(pair)===kind.kind),
})).filter(group => group.items.length));
const list = computed(() => groups.value.flatMap(group => group.items));
const selected = ref('');
const writing = ref(false);
const error = ref('');
const locked = computed(() => !props.ready || busy.value || writing.value);
const panel = ref<HTMLElement>();
const editor = ref<HTMLTextAreaElement>();
const drafts = reactive(new Map<string,{ version:string; text?:string; choice?:string }>());
const draft = computed(() => drafts.get(selected.value));
const current = computed(() => {
  if (!props.ready) return;
  const pair = list.value.find(item => item.groupId===selected.value);
  // A refresh may replace an original without changing its id. The user must
  // explicitly select the new comparison before any action can apply to it.
  if (pair && draft.value?.version===JSON.stringify(pair)) return pair;
});
const currentKind = computed(() => current.value && suggestionKind(current.value));
const modelText = computed(() => {
  const text = current.value?.suggestedText;
  if (current.value?.kind==='conflict' || typeof text!=='string' || !text.trim()) return '';
  return current.value?.rows[0].category==='knowledge' ? knowledgeText(text) : text;
});
const merged = computed(() => modelText.value ? draft.value?.text ?? modelText.value : '');
// The core compares the accepted draft with its original to preserve evidence.
const mergeText = computed(() => merged.value.trim()===modelText.value.trim()
  ? current.value?.suggestedText?.trim() ?? '' : merged.value.trim());
const overLimit = computed(() => !withinTextLimit(mergeText.value,2000));
const canDecide = computed(() => !!current.value && !locked.value && (current.value.kind==='conflict'
  ? current.value.memoryIds.includes(draft.value?.choice ?? '') : !!merged.value.trim() && !overLimit.value));
const chats = computed(() => new Map(client.snapshot?.chats.map(chat => [chat.chatId,chat.name])));
const nameOf = (id:string) => chats.value.get(id) || '不可用会话';
function scope(row: AgentMemory) {
  if (row.scope==='global' || !row.allowedChatIds.length) return scopeLabel(row);
  return row.allowedChatIds.map(nameOf).join('、');
}
function source(row: AgentMemory) {
  const origins = row.source.origins?.length ? row.source.origins : [{chatId:row.chatId, type:row.source.type}];
  return [...new Set(origins.map(origin => memorySourceLabel(origin,chats.value)))].join('、');
}
const updated = new Intl.DateTimeFormat('zh-CN',{month:'long',day:'numeric'}).format;
function parts(pair: SuggestionPair, index: number) {
  const text = memoryText(pair.rows[index]);
  if (pair.kind!=='conflict') return [{text,mark:false}];
  const tokens = /((?:星期|礼拜|周)[一二三四五六日天]|上午|下午|晚上|早上|邮件|电话|短信|微信|飞书|启动|取消|不要|不能|不允许|无需|禁止|不得|不|[a-zA-Z]+|\d+(?:[:：.]\d+)*%?|[〇零一二三四五六七八九十百千两]+(?:天|小时|分钟|点|次|号|月|日|元|个|句|条))/gu;
  const other:string[] = memoryText(pair.rows[1-index]).match(tokens) ?? [];
  const parts = text.split(tokens);
  // Equal values in different positions can reverse an interval.
  const aligned = parts.length===other.length*2+1;
  return parts.map((text,i) => ({text,mark:i%2===1 && (aligned ? other[(i-1)/2]!==text : !other.includes(text))}));
}

type Resolution = MethodMap['memory.resolve'];
type Decision = Exclude<Resolution['action'],'undo'> | 'evidence';
const receipts = { merge:'已合并为 1 条', keep:'已保留两条', choose:'已停用另一条', evidence:'已核对依据' };
const last = ref<{ action:Decision; groupId:string; changeId?:string }>();
const totals = reactive({merge:0,keep:0,choose:0,evidence:0});
const summary = computed(() => [
  totals.merge && '已合并 '+totals.merge+' 组',
  totals.keep && '保留原样 '+totals.keep+' 组',
  totals.choose && '已解决冲突 '+totals.choose+' 组',
  totals.evidence && '已核对依据 '+totals.evidence+' 组',
].filter(Boolean).join(' · '));
const done = computed(() => !!last.value && props.ready && !writing.value && !list.value.length && !selected.value);
let preferred = '';
let closed = false;
onBeforeUnmount(() => { closed=true; });
function pick(pair?: SuggestionPair) {
  if (!pair || locked.value) return;
  const version = JSON.stringify(pair);
  if (drafts.get(pair.groupId)?.version!==version) drafts.set(pair.groupId,{version});
  selected.value=pair.groupId;
  error.value='';
}
// Wait for all pages of the saved list after each change. A temporary empty
// list while loading cannot finish review or select the wrong originals.
watch([list,locked], () => {
  if (!locked.value && !selected.value && list.value.length) {
    pick(list.value.find(item => item.groupId===preferred) ?? list.value[0]);
  }
},{immediate:true});
// Move keyboard focus to the newly shown group rather than leaving it on a
// confirmation button, including after a paginated refresh or an undo.
watch([panel,()=>current.value?.groupId,done], () => {
  if (!panel.value || !(current.value || done.value)) return;
  const candidates = panel.value.querySelectorAll<HTMLElement>(done.value
    ? '.actions .btn.primary' : '.organization-queue [aria-current], .organization-queue select');
  for (const target of candidates) {
    if (!target.getClientRects().length) continue;
    target.focus({preventScroll:true});
    target.scrollIntoView({block:'nearest'});
    break;
  }
},{flush:'post'});
function switchGroup(event:Event) {
  const id=(event.target as HTMLSelectElement).value;
  pick(list.value.find(item => item.groupId===id));
}
function next() {
  const index = list.value.findIndex(item => item.groupId===selected.value);
  if (index>=0) return list.value[index+1] ?? list.value[0];
}
function amend() {
  if (!modelText.value || !draft.value || locked.value) return;
  if (draft.value.text!==undefined) draft.value.text=undefined;
  else {
    draft.value.text=merged.value;
    void nextTick(() => editor.value?.focus());
  }
}
async function submit(params: Resolution) {
  if (closed || locked.value) return;
  const previous = last.value;
  if (params.action==='undo') {
    if (!previous?.changeId || previous.changeId!==params.changeId) return;
  } else if (!current.value || params.groupId!==current.value.groupId) return;
  const evidence = params.action==='choose' && current.value?.evidenceOnly;
  const nextId = next()?.groupId ?? '';
  writing.value=true;
  error.value='';
  let message='';
  const result = await client.call('memory.resolve',params,{
    onMemoryError:value=>{message=value;},
  }) as {memoryResolution?:{changeId?:string}} | undefined;
  if (closed) return;
  if (!result?.memoryResolution) {
    error.value=message || '未能核对处理结果，请重新查看整理建议。';
  } else {
    if (params.action==='undo' && previous) {
      totals[previous.action]--;
      preferred=previous.groupId;
      last.value=undefined;
    } else if (params.action!=='undo') {
      const action = evidence ? 'evidence' : params.action;
      totals[action]++;
      preferred=nextId;
      last.value={action,groupId:params.groupId,changeId:result.memoryResolution.changeId};
      drafts.delete(params.groupId);
    }
    selected.value='';
  }
  writing.value=false;
}
function decide(groupId: string) {
  if (!current.value || groupId!==current.value.groupId || !canDecide.value) return;
  if (current.value.kind==='conflict') {
    if (draft.value?.choice) return submit({action:'choose',groupId,memoryId:draft.value.choice});
    return;
  }
  return submit({action:'merge',groupId,text:mergeText.value});
}
function close() {
  if (!writing.value) emit('close');
}
</script>

<template>
  <Modal open surface title="记忆整理建议" @update:open="close">
    <section ref="panel" class="memory-organization">
      <header class="dlg-title" :data-tauri-drag-region="client.macDragRegion">
        <h2 aria-hidden="true">记忆整理建议</h2>
        <span v-if="ready && list.length" aria-live="polite">{{list.length}} 组待处理</span>
        <button class="cross" aria-label="关闭整理建议" :disabled="writing" @click="close"><Icon name="x"/></button>
      </header>
      <div v-if="done" class="organization-complete" role="status">
        <span><Icon name="check"/></span>
        <h3>整理建议已全部处理</h3>
        <p>{{summary}}</p>
      </div>
      <div v-else class="organization-body">
        <section class="organization-queue" aria-label="整理建议列表">
          <section v-for="group in groups" :key="group.kind" :data-kind="group.kind">
            <h3><Icon :name="group.icon"/>{{group.label}}<span>{{group.items.length}}</span></h3>
            <button v-for="item in group.items" :key="item.groupId" :aria-current="current?.groupId===item.groupId || undefined"
              :disabled="locked" @click="pick(item)">
              {{item.title}}<Icon v-if="current?.groupId===item.groupId" name="right"/>
            </button>
          </section>
          <div v-if="list.length" class="organization-picker">
            <select aria-label="选择整理建议" :value="current?.groupId ?? ''" :disabled="locked" @change="switchGroup">
              <option v-if="!current" value="" disabled>选择整理建议</option>
              <template v-for="group in groups" :key="group.kind">
                <option v-for="item in group.items" :key="item.groupId" :value="item.groupId">{{group.compact}} · {{item.title}}</option>
              </template>
            </select>
            <span v-if="current">{{list.indexOf(current)+1}} / {{list.length}}</span>
          </div>
        </section>
        <section v-if="current && draft" :key="current.groupId" class="organization-comparison" aria-label="本组建议" aria-live="polite" :data-kind="currentKind">
          <div class="organization-subject">
            <h3>{{current.title}}</h3>
            <span>{{suggestionKinds.find(k=>k.kind===currentKind)?.label}}</span>
          </div>
          <div class="organization-meta">
            <MemoryTypeTag :type="current.rows[0].category"/>
            <span><Icon :name="current.rows[0].scope==='global'?'globe':'messages'"/>{{scope(current.rows[0])}}</span>
            <span><Icon name="clock"/>{{current.rows[0].expiresAtMs==null?'长期有效':dateLabel(current.rows[0].expiresAtMs)+' 到期'}}</span>
          </div>
          <p v-if="current.kind==='conflict'" class="organization-warning">
            <Icon :name="current.evidenceOnly?'book':'warning'"/>{{current.evidenceOnly?'两条记录的内容相同，依据有更新。请选择要保留的记录。':'两条记忆的内容有冲突，请选择现在仍然适用的一条。'}}
          </p>
          <div class="organization-originals" :role="current.kind==='conflict'?'radiogroup':'group'"
            :aria-label="current.kind==='conflict'?'选择继续使用的记忆':'两条已确认的记忆'">
            <component :is="current.kind==='conflict'?'label':'div'" v-for="(row,index) in current.rows" :key="row.memoryId" class="organization-source">
              <input v-if="current.kind==='conflict'" v-model="draft.choice" type="radio" name="organization-choice"
                :value="row.memoryId" :disabled="locked"/>
              <span v-else>{{index+1}}</span>
              <div>
                <p class="vs-preserve-text"><template v-for="(part,i) in parts(current,index)" :key="i"><mark v-if="part.mark">{{part.text}}</mark><template v-else>{{part.text}}</template></template></p>
                <small><template v-if="current.evidenceOnly">{{index===0?'原有记录':'新增依据'}} · </template>来自{{source(row)}} · {{updated(row.updatedAtMs)}}更新</small>
              </div>
            </component>
          </div>
          <div v-if="modelText" class="organization-merge">
            <header>
              <Icon name="merge"/>建议合并为 1 条
              <button v-if="draft.text===undefined" class="text" aria-label="编辑合并后的内容" :disabled="locked" @click="amend"><Icon name="edit"/>编辑</button>
              <button v-else class="text" :disabled="locked" @click="amend"><Icon name="undo"/>还原建议</button>
            </header>
            <textarea v-if="draft.text!==undefined" ref="editor" v-model="draft.text" class="vs-input" rows="3"
              aria-label="合并后的内容" :disabled="locked"/>
            <p v-else class="vs-preserve-text">{{merged}}</p>
            <p v-if="overLimit" role="alert">合并后的内容过长，请编辑精简后再确认。</p>
          </div>
          <p v-if="current.kind!=='conflict'&&!modelText" class="organization-warning" role="alert">缺少模型生成的合并建议，请重新整理。</p>
          <p v-else class="organization-effect">
            <Icon name="shieldcheck"/>
            <span v-if="current.kind==='conflict'">保留选中的记忆，另一条将停用。</span>
            <span v-else>保留两条记忆的来源，适用范围和有效期不变。</span>
          </p>
        </section>
        <div v-else class="organization-comparison" role="status">
          {{!ready||writing?'正在核对记忆…':'记忆或建议已变更，请重新选择要核对的建议。'}}
        </div>
      </div>
      <footer class="actions">
        <p v-if="error" role="alert">{{error}}</p>
        <div role="status">
          <template v-if="last">
            <Icon name="check"/>{{receipts[last.action]}}
            <button v-if="last.changeId" class="text" :disabled="locked" @click="submit({action:'undo',changeId:last.changeId})"><Icon name="undo"/>撤销</button>
          </template>
          <template v-else>仅整理已确认的记忆</template>
        </div>
        <template v-if="current" :key="current.groupId">
          <button v-if="list.length>1" class="text" aria-label="暂时跳过本组" :disabled="locked" @click="pick(next())">跳过</button>
          <button class="btn" :disabled="locked" @click="submit({action:'keep',groupId:current.groupId})">两条都保留</button>
          <button class="btn primary" :disabled="!canDecide" @click="decide(current.groupId)">{{current.kind==='conflict'?'确认保留':'确认合并'}}</button>
        </template>
        <button v-else class="btn primary" :disabled="writing" @click="close">返回记忆</button>
      </footer>
    </section>
  </Modal>
</template>

<style src="../memory-organization.css"></style>
