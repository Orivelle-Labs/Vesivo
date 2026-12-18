<script setup lang="ts">
import { computed } from 'vue';
import { useRouter } from 'vue-router';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const router = useRouter();
const grant = computed(() => client.snapshot?.readGrants?.find(g => g.scope === 'global'
  && g.decision === 'allowed' && (g.expiresAtMs === null || g.expiresAtMs > client.now)));
const collecting = computed(() => grant.value?.automatic === true && !grant.value.collectionPaused);
const enabled = computed(() => !!client.snapshot?.agent.enabled);
const locked = computed(() => client.busy || client.snapshot?.runtime.sleeping);
function manage() {
  client.conversationPanel = {kind:'global'};
}
async function switchCollection() {
  const g = grant.value;
  if (!g) { client.conversationPanel = {kind:'inbox'}; return; }
  if (!g.automatic) { manage(); return; }
  const paused = collecting.value;
  if (await client.call('reading.pause', {grantId:g.grantId, paused}))
    client.notify(paused ? '自动收集已暂停。' : '已恢复收信。');
}
async function switchAgent() {
  const start = !enabled.value;
  if (start) {
    if (!client.modelReady) { await router.push('/settings'); client.notify('请先连接模型。'); return; }
    const agent = client.snapshot?.agent;
    if (!agent?.defaultPolicy && !agent?.policies.some(p => p.enabled && !p.revoked)) {
      client.conversationPanel = {kind:grant.value ? 'global' : 'inbox'};
      return;
    }
  }
  if (await client.call('agent.configure', {enabled:start}))
    client.notify(start ? '已继续处理。' : client.collecting ? '处理已暂停，继续收信。' : '处理已暂停。');
}
</script>
<template>
  <div class="controls" role="group" aria-label="收集与处理">
    <button v-if="!client.feishuReady" :disabled="!client.snapshot || client.busy" @click="client.connectionOpen=true">
      <Icon name="plug"/>开始连接
    </button>
    <button v-else-if="client.snapshot?.runtime.paused" :disabled="locked" @click="client.call('runtime.pause',{paused:false})">
      <Icon name="play"/>继续活动
    </button>
    <template v-else>
      <button role="switch" :aria-checked="collecting" :title="collecting ? '暂停收集' : grant?.automatic ? '继续收集' : '开启收信'"
        :disabled="locked" @click="switchCollection"><Icon name="inbox"/>自动收集<i aria-hidden="true"/></button>
      <button role="switch" :aria-checked="enabled" :title="enabled ? '暂停处理' : !client.modelReady ? '核对模型' : '继续处理'"
        :disabled="locked" @click="switchAgent"><Icon name="sparkle"/>自主代理<i aria-hidden="true"/></button>
    </template>
    <button v-if="client.feishuReady" class="manage" aria-haspopup="dialog" title="收集与处理" @click="manage">
      <Icon name="settings"/>管理
    </button>
  </div>
</template>
