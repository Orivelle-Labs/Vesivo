<script setup lang="ts">
import { dateLabel } from '../agent';
import { useClientStore } from '../stores/client';
import { useLocalPage } from '../composables/useLocalPage';

type RecordRow = {sampleId:string;chatId:string;at:number;source:'manual'|'edit'|'outcome';text:string};
const sources = {manual:'本人回复', edit:'修改后发送', outcome:'任务结果'};
const client = useClientStore();
const {items,offset,total,loaded,loading,limit,load} = useLocalPage<RecordRow>('memory.list','samples','memoryCount',10,'samples');
const chatName = (id:string) => client.snapshot?.chats.find(c=>c.chatId===id)?.name||'会话';
</script>
<template>
  <article v-for="row in items" :key="row.sampleId" class="vs-learning-record">
    <div class="vs-field-help">{{sources[row.source]}} · {{chatName(row.chatId)}} · {{dateLabel(row.at)}}</div>
    <p class="vs-preserve-text">{{row.text}}</p>
  </article>
  <p v-if="!items.length" class="vs-field-help">{{loading?'正在加载…':loaded?'暂无待总结内容':'无法读取记录'}}</p>
  <div v-if="total>limit" class="vs-form-actions">
    <button class="vs-button vs-button-small" :disabled="!offset||loading" @click="load(offset-limit)">上一页</button>
    <span class="vs-field-help">{{offset+1}}–{{Math.min(offset+limit,total)}} / {{total}}</span>
    <button class="vs-button vs-button-small" :disabled="offset+limit>=total||loading" @click="load(offset+limit)">下一页</button>
  </div>
</template>
