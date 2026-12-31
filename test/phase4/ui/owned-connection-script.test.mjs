import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { componentScript } from './component-script-fixture.mjs';
import { canCancelFeishuConnection } from '../../../client/external-state.ts';

test('actual connection setup invalidates consent on profile/session changes and never cancels a legacy shared flow', async t => {
  const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
  assert.deepEqual(errors, []);
  const calls = [], scope = Vue.effectScope(); t.after(() => scope.stop());
  const connection = Vue.reactive({ profile: 'vesivo-owned-v1', independentStorageAccepted: true, assetState: 'verified', identityState: 'verified', oauthState: 'waiting_browser', sessionId: 'fixture-session' });
  const client = Vue.reactive({ snapshot: { connection }, nativeAvailable:true, externalProfileReady: true, connectionOpen: true,
    get ownedFeishuProfile() { return this.externalProfileReady && connection.profile === 'vesivo-owned-v1' && connection.independentStorageAccepted; },
    call: async (method, params) => { calls.push({ method, params }); return {}; },
  });
  const component = componentScript(descriptor, { vue: Vue, './MentionInboxSettings.vue':{default:()=>null}, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: {} }, './Icon.vue': { default: {} }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  assert.deepEqual(calls, []);
  ui.toolCapabilities.value = ['reply']; await Vue.nextTick(); ui.toolsConsent.value = true; ui.archiveConsent.value = true;
  connection.profile = 'reconnect-required'; connection.independentStorageAccepted = false; await Vue.nextTick();
  assert.equal(ui.archiveConsent.value, false); assert.equal(ui.toolsConsent.value, false); assert.deepEqual(ui.toolCapabilities.value, []);
  assert.equal(ui.preparationDone.value, false); assert.equal(ui.identityDone.value, false); assert.equal(ui.activeFlow.value, false);
  ui.toolCapabilities.value = ['reply']; await Vue.nextTick(); ui.toolsConsent.value = true;
  await ui.authorizeTools(); assert.deepEqual(calls, [], 'legacy identity cannot approve SDK capabilities through stale local consent');
  await ui.close(false); assert.deepEqual(calls, [], 'closing a legacy flow must not use its shared credentials or attempt');
  client.connectionOpen = true; client.externalProfileReady = false; await Vue.nextTick();
  await ui.start('create'); assert.deepEqual(calls, []);
  client.externalProfileReady = true; await Vue.nextTick();
  await ui.start('create'); assert.deepEqual(calls, [{ method: 'connection.prepare', params: { acceptIndependentStorage: true } }]);
  assert.equal(ui.preparationDone.value, false, 'only a new worker snapshot can attest ownership');
});

test('actual connection close stops an owned flow after protection loss without starting any external work', async t => {
  const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ConnectionDialog.vue', import.meta.url), 'utf8'));
  assert.deepEqual(errors, []);
  const calls = [], scope = Vue.effectScope(); t.after(() => scope.stop());
  const connection = Vue.reactive({ profile: 'vesivo-owned-v1', independentStorageAccepted: true, assetState: 'verified', identityState: 'unverified', oauthState: 'waiting_browser', sessionId: 'fixture-session' });
  const client = Vue.reactive({ snapshot: { connection }, nativeAvailable:true, externalProfileReady: true, connectionOpen: true,
    get ownedFeishuProfile() { return this.externalProfileReady && connection.profile === 'vesivo-owned-v1' && connection.independentStorageAccepted; },
    call: async (method, params) => { calls.push({ method, params }); return {}; },
  });
  const component = componentScript(descriptor, { vue: Vue, './MentionInboxSettings.vue':{default:()=>null}, './ConnectionArt.vue':{default:()=>null}, './ConversationAvatar.vue':{default:()=>null}, 'vue-router': { useRouter: () => ({ push: async () => {} }) }, './Modal.vue': { default: {} }, './Icon.vue': { default: {} }, '../stores/client': { useClientStore: () => client }, '../external-state': { canCancelFeishuConnection } });
  const ui = scope.run(() => component.setup({}, { expose() {} }));
  assert.deepEqual(calls, []);
  client.externalProfileReady = false; await Vue.nextTick();
  assert.equal(ui.preparationDone.value, false); assert.equal(ui.activeFlow.value, false); assert.equal(ui.cancellableFlow.value, true);
  await ui.close(false);
  assert.deepEqual(calls, [{ method: 'connection.cancel', params: {} }]); assert.equal(client.connectionOpen, false);
  connection.profile = 'reconnect-required'; await Vue.nextTick();
  assert.equal(ui.cancellableFlow.value, false); await ui.close(false);
  assert.equal(calls.length, 1, 'the legacy record is never passed to cancellation');
});
