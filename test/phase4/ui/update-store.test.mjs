import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import test from 'node:test';
import { emit } from '@tauri-apps/api/event';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { createPinia, setActivePinia } from 'pinia';
import { nextTick } from 'vue';

const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useUpdates } = await import('../../../client/stores/updates.ts');
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();

const currentVersion = '1.2.17';
const success = (request, data) => ({ requestId:request.requestId, revision:1, ok:true, data });

async function fixture(t, respond) {
  const calls = [];
  const previous = { window:globalThis.window, isTauri:globalThis.isTauri, __VESIVO_VERSION__:globalThis.__VESIVO_VERSION__ };
  Object.assign(globalThis, { window:{ crypto:globalThis.crypto }, isTauri:true, __VESIVO_VERSION__:'v'+currentVersion });
  mockIPC((command, { request }) => {
    assert.equal(command, 'vesivo_call');
    calls.push(request.method);
    return respond(request);
  }, { shouldMockEvents:true });
  setActivePinia(createPinia());
  const client = useClientStore(), updates = useUpdates();
  t.after(() => {
    updates.dispose();
    client.dispose();
    clearMocks();
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete globalThis[key];
      else globalThis[key] = value;
    }
  });
  client.snapshot = { revision:1, connection:{}, runtime:{}, preferences:{automaticUpdates:true},
    data:{}, chats:[], agent:{tasks:[],memories:[],approvals:[],policies:[]} };
  await nextTick();
  updates.start();
  await new Promise(resolve => setImmediate(resolve));
  return { calls, updates };
}

test('major guidance and unexpected check replies never grant a package action', async t => {
  let data = { status:'major', currentVersion, version:'2.0.0' };
  const { calls, updates } = await fixture(t, request => success(request, data));
  assert.equal(updates.status, 'major');
  assert.equal(updates.offered, true);
  assert.equal(updates.ready, false);
  await updates.perform('download');
  await updates.perform('install');
  await updates.perform('openNotes', true);
  assert.deepEqual(calls, ['update.check']);

  data = { status:'verified', currentVersion, version:'1.3.0' };
  await updates.perform('check', true);
  assert.equal(updates.ready, true);
  await updates.perform('install', true);
  await updates.perform('openNotes');
  assert.deepEqual(calls, ['update.check', 'update.check']);
  data = { status:'available', currentVersion:'2.0.0', version:'2.0.1' };
  await updates.perform('check', true);
  assert.ok(updates.error);
  assert.equal(updates.offered, false);
  assert.deepEqual(calls, ['update.check', 'update.check', 'update.check']);
  for (const [status, version] of [
    ['available','2.0.0'], ['verified','2.0.0'], ['verified','1.4.0'], ['available','1.2.16'],
    ['major','1.3.0'], ['major','3.0.0'], ['major','2.0.00'], ['major','2.0.0#other'],
  ]) {
    data = { status, currentVersion, version };
    const count = calls.length;
    await updates.perform('check', true);
    assert.ok(updates.error, JSON.stringify(data));
    assert.equal(updates.offered, false);
    assert.equal(updates.target, '');
    assert.deepEqual(calls.slice(count), ['update.check']);
  }
});

test('a cancelled transfer and a confirmed notes request cannot act on each other', async t => {
  const transfer = Promise.withResolvers(), cancel = Promise.withResolvers(), notes = Promise.withResolvers();
  let downloadId, cancelledId;
  let data = { status:'available', currentVersion, version:'1.2.18' };
  const { calls, updates } = await fixture(t, request => {
    switch (request.method) {
      case 'update.check': return success(request, data);
      case 'update.download': downloadId = request.requestId; return transfer.promise;
      case 'update.cancel': cancelledId = request.params.downloadId; return cancel.promise;
      case 'update.openNotes': return notes.promise.then(() => success(request, data));
    }
  });
  assert.equal(updates.operation, 'download');
  const cancelling = updates.cancel();
  await updates.cancel();
  await updates.perform('check', true);
  await updates.perform('openNotes');
  assert.equal(cancelledId, downloadId);
  assert.deepEqual(calls, ['update.check','update.download','update.cancel']);
  transfer.resolve({ requestId:downloadId, ok:false, error:{kind:'process',message:'下载已取消。'} });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(updates.error, '');
  assert.equal(updates.status, 'available');
  data = { status:'major', currentVersion, version:'2.0.0' };
  await updates.perform('check', true);
  const opening = updates.perform('openNotes');
  await updates.perform('openNotes');
  await updates.perform('check', true);
  await updates.cancel();
  await emit('vesivo://update-progress', {requestId:downloadId, downloaded:5, total:10});
  cancel.reject(Error('late reply'));
  await cancelling;
  assert.equal(updates.operation, 'openNotes');
  assert.equal(updates.progressLabel, '');
  notes.resolve();
  await opening;
  assert.equal(updates.error, '');
  assert.equal(updates.cancelling, false);
  assert.equal(updates.status, 'major');
  assert.deepEqual(calls, ['update.check','update.download','update.cancel','update.check','update.openNotes']);
});
