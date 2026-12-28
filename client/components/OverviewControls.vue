<script setup lang="ts">
import { computed } from 'vue';
import { useRouter } from 'vue-router';
import Icon from './Icon.vue';
import { useClientStore } from '../stores/client';

const client = useClientStore();
const router = useRouter();
const grant = computed(() => client.globalRead);
const collecting = computed(() => grant.value?.automatic === true && !grant.value.collectionPaused);
const enabled = computed(() => !!client.snapshot?.agent.enabled);
const needsCollection = computed(() => !enabled.value && grant.value?.automatic && grant.value.collectionPaused);
const locked = computed(() => client.busyFor('controls') || client.snapshot?.runtime.sleeping);
function manage() {
  client.error = null;
  client.conversationPanel = {kind:'agent'};
}
async function switchCollection() {
  const g = grant.value;
  if (!g?.automatic) { client.conversationPanel = {kind:'inbox'}; return; }
  const paused = collecting.value;
  const stopAgent = paused && enabled.value;
  if (await client.call('reading.pause', {grantId:g.grantId, paused}))
    client.notify(stopAgent ? '已暂停自动收集和自主代理。' : paused ? '自动收集已暂停。' : '已恢复收信。');
}
async function switchAgent() {
  const start = !enabled.value;
  if (start) {
    if (!client.modelReady) { await router.push('/settings'); client.notify('请先连接模型。'); return; }
    const policy = client.snapshot?.agent.defaultPolicy;
    const current = policy?.enabled && policy.modelConsent && policy.modelFingerprint === client.snapshot?.model?.fingerprint
      && (policy.expiresAtMs === null || policy.expiresAtMs > client.now) && policy.readGrantId === grant.value?.grantId;
    const custom = client.snapshot?.agent.policies.some(p => !p.inherited && p.enabled && !p.revoked && !p.readBlocked);
    if (!current && (grant.value?.automatic || !custom)) {
      client.conversationPanel = {kind:'drafts'};
      return;
    }
  }
  if (await client.call('agent.configure', {enabled:start}))
    client.notify(start ? '已继续处理。' : client.collecting ? '处理已暂停，继续收信。' : '处理已暂停。');
}
</script>
<template>
  <div class="controls" role="group" aria-label="收集与处理">
    <button v-if="!client.feishuReady" :disabled="!client.snapshot || client.snapshot.connection.identityState==='restoring' || client.busy" @click="client.connectionOpen=true">
      <Icon name="plug"/>{{client.connectionPrompt.action}}
    </button>
    <button v-else-if="client.snapshot?.runtime.paused" :disabled="client.busy || client.snapshot.runtime.sleeping" @click="client.call('runtime.pause',{paused:false})">
      <Icon name="play"/>继续活动
    </button>
    <template v-else>
      <button role="switch" :aria-checked="collecting" :title="collecting ? '暂停收集' : grant?.automatic ? '继续收集' : '开启收信'"
        :disabled="locked" @click="switchCollection"><Icon name="inbox"/>自动收集<i aria-hidden="true"/></button>
      <button role="switch" :aria-checked="enabled" :title="needsCollection ? '请先恢复自动收集' : enabled ? '暂停处理' : !client.modelReady ? '核对模型' : '继续处理'"
        :disabled="locked || needsCollection" @click="switchAgent"><Icon name="sparkle"/>自主代理<i aria-hidden="true"/></button>
    </template>
    <button v-if="client.feishuReady" class="manage" aria-haspopup="dialog" title="自主代理设置" @click="manage">
      <Icon name="settings"/>管理
    </button>
  </div>
</template>
