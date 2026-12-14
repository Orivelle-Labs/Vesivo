<script setup lang="ts">
import { ref, watch } from 'vue';
import Modal from './Modal.vue';
import EmptyState from './EmptyState.vue';
import { useClientStore } from '../stores/client';
interface Operation { operationId:string;chatId:string;parentMessageId:string|null;uuid:string;status:string;platformMessageId:string|null;createdAtMs:number;updatedAtMs:number;bodyDeleted:boolean }
const props = defineProps<{ open:boolean }>();
defineEmits<{ 'update:open':[value:boolean] }>();
const client = useClientStore();
const operations = ref<Operation[]>([]);
const total = ref(0);
const offset = ref(0);
const loaded = ref(false);
let generation = 0;
const statusLabels:Record<string,string> = {prepared:'已准备',sending:'发送状态待核对',accepted:'平台已接受',verified:'已严格回查',rejected:'已拒绝',unknown:'结果未知，禁止自动重发'};
async function load(nextOffset=0) {
  const requestGeneration=++generation;
  const alias=client.snapshot?.connection.accountAlias;
  const result = await client.call('data.operations',{offset:nextOffset,limit:20});
  if(requestGeneration!==generation||alias!==client.snapshot?.connection.accountAlias||!props.open)return;
  if (result && typeof result==='object' && 'operations' in result && Array.isArray(result.operations)) {
    operations.value=result.operations as Operation[];
    total.value='total' in result && typeof result.total==='number' ? result.total : operations.value.length;
    offset.value=nextOffset;loaded.value=true;
  }
}
watch(()=>props.open,open=>{generation++;operations.value=[];loaded.value=false;if(open)void load();});
watch(()=>client.snapshot?.connection.accountAlias,()=>{generation++;operations.value=[];loaded.value=false;offset.value=0;total.value=0;if(props.open)void load();});
</script>
<template><Modal :open="open" title="本机操作账本" description="此处只查看已有消息操作记录。平台接受与严格回查分开记录，结果未知的动作不会自动重发。" wide @update:open="$emit('update:open',$event)"><div v-for="operation in operations" :key="operation.operationId" class="vs-operation-card"><div class="vs-row-title"><strong>{{ statusLabels[operation.status] || '已有操作记录' }}</strong><span class="vs-chip neutral">{{ operation.bodyDeleted ? '正文已删除' : '保留核对记录' }}</span></div><p class="vs-field-help">创建于 {{ new Date(operation.createdAtMs).toLocaleString('zh-CN') }} · 最后更新 {{ new Date(operation.updatedAtMs).toLocaleString('zh-CN') }}</p><details class="vs-field-help"><summary>查看本机关联 ID</summary><dl class="vs-id-list"><dt>逻辑操作</dt><dd>{{ operation.operationId }}</dd><dt>UUID</dt><dd>{{ operation.uuid }}</dd><dt>会话</dt><dd>{{ operation.chatId }}</dd><template v-if="operation.platformMessageId"><dt>平台记录</dt><dd>{{ operation.platformMessageId }}</dd></template><template v-if="operation.parentMessageId"><dt>父消息</dt><dd>{{ operation.parentMessageId }}</dd></template></dl></details></div><EmptyState v-if="loaded && !operations.length" icon="clock" title="尚无操作记录" detail="获准发送与回复后，会在这里保留状态、UUID及平台核对结果。日程进展请查看关联任务。" compact /><p v-if="!loaded" class="vs-field-help vs-gap-top">正在读取本机账本…</p><div v-if="total>20" class="vs-form-actions"><button class="vs-button vs-button-small" type="button" :disabled="offset===0||client.busy" @click="load(Math.max(0,offset-20))">上一页</button><span class="vs-field-help">{{ offset+1 }}–{{ Math.min(offset+20,total) }} / {{ total }}</span><button class="vs-button vs-button-small" type="button" :disabled="offset+20>=total||client.busy" @click="load(offset+20)">下一页</button></div></Modal></template>
