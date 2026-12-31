<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { TopicRow } from '../../shared/ipc';
import { pageSize, topicFilters, type TopicDirectory } from '../composables/useTopicDirectory';
import { threadOptions } from '../conversations';
import { timeLabel } from '../conversation-history';
import { plainMessageText } from '../message-text';
import { useClientStore } from '../stores/client';
import Icon from './Icon.vue';
import TopicMark from './TopicMark.vue';

const props = defineProps<{directory:TopicDirectory; busy:boolean; trigger?:HTMLElement}>();
const emit = defineEmits<{choose:[id:string, query:string]}>();
const client = useClientStore();
const d = props.directory;
const panel = ref<HTMLElement>(), input = ref<HTMLInputElement>(), results=ref<HTMLElement>();
const text = computed({get:()=>d.query,set:value=>d.find(value)});
const query = computed(()=>d.query.trim());
const titles = computed(()=>new Map(threadOptions(d.page?.topics ?? []).map(o=>[o.value,o.label])));
function snippet(row:TopicRow) {
  const body = plainMessageText(row.snippet || '',false,true);
  if (!query.value) return row.mentionedMe ? body.replace(/^@我\s+/,'') : body;
  const at = body.toLowerCase().indexOf(query.value.toLowerCase());
  return at>7 ? '…'+Array.from(body.slice(0,at)).slice(-5).join('')+body.slice(at) : body;
}
function focus() { input.value?.select(); }
function clear() { d.find(''); focus(); }
function choose(row?:TopicRow) {
  if (row && !props.busy && !d.loading) emit('choose',row.threadId,query.value);
}
function keys(event:KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key==='Enter' && event.target===input.value) {
    event.preventDefault();
    choose(d.page?.topics[0]);
  } else if (event.key==='ArrowDown' || event.key==='ArrowUp') {
    const rows=Array.from(results.value?.querySelectorAll<HTMLButtonElement>('.topic-entry:enabled') ?? []);
    if (!rows.length) return;
    event.preventDefault();
    const i=rows.indexOf(event.target as HTMLButtonElement);
    rows[event.key==='ArrowDown' ? (i+1)%rows.length : (i<=0 ? rows.length : i)-1].focus();
  }
}
function outside(e:Event) {
  if (!panel.value?.contains(e.target as Node) && !props.trigger?.contains(e.target as Node)) d.close();
}
onMounted(()=>{
  document.addEventListener('pointerdown',outside,true);
  document.addEventListener('focusin',outside,true);
});
onBeforeUnmount(()=>{
  document.removeEventListener('pointerdown',outside,true);
  document.removeEventListener('focusin',outside,true);
});
watch(()=>d.page?.offset,()=>{ if (results.value) results.value.scrollTop=0; },{flush:'post'});
defineExpose({focus,clear});
</script>

<template>
  <section id="topic-index" ref="panel" class="topic-index" aria-label="本群话题列表" @keydown="keys">
    <div class="topic-heading">
      <h2>本群话题</h2><b v-if="d.page" class="tag">{{d.page.total}}</b>
      <span class="spacer"/><Icon name="sortRecent"/>最近回复
    </div>
    <label class="searchbar">
      <Icon name="search"/>
      <input ref="input" v-model="text" type="search" autocomplete="off" spellcheck="false"
        aria-label="在本群搜索话题、正文或发言人" placeholder="搜索话题、正文或发言人"
        :disabled="busy">
      <button v-if="text" class="icon" aria-label="清空搜索" :disabled="busy" @click="clear"><Icon name="x"/></button>
      <kbd v-else>{{client.isWindows?'Ctrl+F':'⌘ F'}}</kbd>
    </label>
    <div class="topic-filters" role="group" aria-label="话题筛选">
      <button v-for="(label,key) in topicFilters" :key="key" type="button" :aria-label="label"
        :aria-pressed="d.filter===key" :disabled="busy" :title="key==='at'?'提到我或 @所有人的话题':undefined"
        @click="d.find(d.query,key)">
        {{label}}<b v-if="d.page && (key==='at'||key==='pending')">{{d.page.counts[key]}}</b>
      </button>
    </div>
    <div ref="results" class="topic-results" :aria-busy="d.loading">
      <div v-if="d.failed" class="topic-empty" role="alert">无法加载本群话题<button class="plain manage" @click="d.retry">重新加载</button></div>
      <button v-for="row in d.page?.topics" :key="row.threadId" type="button" class="topic-entry"
        :disabled="busy || d.loading" :aria-current="row.threadId===d.selected"
        :title="titles.get(row.threadId)+' · '+row.threadId" @click="choose(row)">
        <span><Icon v-if="row.threadId===d.selected" name="check"/><strong class="ellipsis"><TopicMark :text="titles.get(row.threadId) || row.threadId" :query="query"/></strong>
          <time>{{timeLabel(row.lastMessageAtMs,true)}}</time>
        </span>
        <span class="topic-preview">
          <b v-if="row.mentionedMe && !query">@我</b><b v-else-if="row.pending && !query" class="tag">待处理</b>
          <span class="ellipsis"><TopicMark :text="row.senderName" :query="query"/>　<TopicMark :text="snippet(row)" :query="query"/></span>
          <small v-if="query && row.hitCount>1">{{row.hitCount}} 条</small>
        </span>
      </button>
      <div v-if="!d.page?.topics.length && !d.failed" class="topic-empty" role="status">
        <template v-if="d.loading">正在查找话题…</template>
        <template v-else-if="d.queryError">{{d.queryError}}</template>
        <template v-else-if="query">没有匹配的话题<button class="plain manage" @click="clear">清空搜索</button></template>
        <template v-else-if="d.filter!=='all'">暂无符合条件的话题<button class="plain manage" @click="d.find('','all')">全部话题</button></template>
        <template v-else>本群还没有收录话题</template>
      </div>
    </div>
    <footer v-if="d.page && (d.page.total>pageSize || query || d.filter!=='all')" class="topic-pages">
      <span aria-live="polite"><template v-if="d.page.total>pageSize">{{d.page.offset+1}}–{{d.page.offset+d.page.topics.length}} / </template>{{d.page.total}} 个话题<template v-if="query"> · 本群已收录消息</template></span>
      <template v-if="d.page.total>pageSize">
        <button class="icon" aria-label="上一页" :disabled="busy || d.loading || d.page.offset===0" @click="d.move(-1)"><Icon name="back"/></button>
        <button class="icon" aria-label="下一页" :disabled="busy || d.loading || d.page.offset+pageSize>=d.page.total" @click="d.move(1)"><Icon name="right"/></button>
      </template>
    </footer>
  </section>
</template>
