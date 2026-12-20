<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Modal from './Modal.vue';
import EmptyState from './EmptyState.vue';
import { useClientStore } from '../stores/client';

interface Operation { operationId:string;chatId:string;parentMessageId:string|null;uuid:string;status:string;platformMessageId:string|null;createdAtMs:number;updatedAtMs:number;bodyDeleted:boolean }
const props = defineProps<{ open:boolean }>();
defineEmits<{ 'update:open':[value:boolean] }>();
const client = useClientStore();
const names = computed(() => new Map(client.snapshot?.chats.map(c => [c.chatId, c.name])));
const operations = ref<Operation[]>([]);
const total = ref(0), offset = ref(0);
const loading = ref(false), failed = ref(false);
let generation = 0;
const statusLabels:Record<string,string> = {
  prepared:'准备发送', sending:'发送中，待核对', accepted:'飞书已接受，待核对', verified:'已核对发送成功',
  rejected:'发送被拒绝', unknown:'结果未知，请在飞书核对',
};
async function load(nextOffset=0) {
  const requestGeneration=++generation;
  loading.value=true;
  const result = await client.call('data.operations',{offset:nextOffset,limit:20});
  if(requestGeneration!==generation||!props.open)return;
  loading.value=false;
  if (result && typeof result==='object' && 'operations' in result && Array.isArray(result.operations)) {
    operations.value=result.operations as Operation[];
    total.value='total' in result && typeof result.total==='number' ? result.total : operations.value.length;
    offset.value=nextOffset;
    failed.value=false;
  } else failed.value=true;
}
watch([()=>props.open,()=>client.snapshot?.connection.accountAlias], ([open])=>{
  generation++;
  operations.value=[];
  failed.value=loading.value=false;
  offset.value=total.value=0;
  if(open)void load();
}, {immediate:true});
</script>
<template>
  <Modal :open="open" title="消息发送记录" description="查看 Vesivo 向飞书发送消息的结果。结果未知时不会自动重发，请先在飞书核对。" wide @update:open="$emit('update:open',$event)">
    <div v-for="operation in operations" :key="operation.operationId" class="vs-operation-card">
      <div class="vs-row-title">
        <strong class="vs-break-anywhere">{{ names.get(operation.chatId) || '未识别会话' }}</strong>
        <span class="vs-chip" :class="{waiting:['sending','unknown','accepted'].includes(operation.status)}">{{ statusLabels[operation.status] || '待核对' }}</span>
      </div>
      <p class="vs-field-help">{{ new Date(operation.createdAtMs).toLocaleString('zh-CN') }} · {{ operation.parentMessageId ? '回复消息' : '发送消息' }}{{ operation.bodyDeleted ? ' · 正文已删除' : '' }}</p>
      <details class="vs-field-help">
        <summary>核对详情</summary>
        <dl class="vs-id-list">
          <dt>最后更新</dt><dd>{{ new Date(operation.updatedAtMs).toLocaleString('zh-CN') }}</dd>
          <dt>会话 ID</dt><dd>{{ operation.chatId }}</dd>
          <template v-if="operation.platformMessageId"><dt>飞书消息 ID</dt><dd>{{ operation.platformMessageId }}</dd></template>
          <template v-if="operation.parentMessageId"><dt>原消息 ID</dt><dd>{{ operation.parentMessageId }}</dd></template>
          <dt>操作 ID</dt><dd>{{ operation.operationId }}</dd>
          <dt>UUID</dt><dd>{{ operation.uuid }}</dd>
        </dl>
      </details>
    </div>
    <p v-if="loading" class="vs-field-help vs-gap-top">正在加载…</p>
    <button v-else-if="failed" class="vs-button" type="button" @click="load(offset)">重新加载</button>
    <EmptyState v-else-if="!operations.length" icon="clock" title="暂无发送记录" detail="通过 Vesivo 发送消息后，可在这里核对结果。" compact />
    <div v-if="total>20" class="vs-form-actions">
      <button class="vs-button vs-button-small" type="button" :disabled="offset===0||client.busy" @click="load(offset-20)">上一页</button>
      <span class="vs-field-help">{{ offset+1 }}–{{ Math.min(offset+20,total) }} / {{ total }}</span>
      <button class="vs-button vs-button-small" type="button" :disabled="offset+20>=total||client.busy" @click="load(offset+20)">下一页</button>
    </div>
  </Modal>
</template>
