import test from 'node:test';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { createPinia, setActivePinia } from 'pinia';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';

// Resolve the frontend's extensionless TypeScript imports without a browser/bundler.
const hook = registerHooks({ resolve(specifier, context, next) {
  try { return next(specifier, context); }
  catch (error) { if (error.code === 'ERR_MODULE_NOT_FOUND' && specifier.startsWith('.')) return next(specifier + '.ts', context); throw error; }
} });
const { useClientStore } = await import('../../../client/stores/client.ts');
hook.deregister();
const resolution = { documentId: 'doc_actual_token', sourceUrl: 'https://fixture.feishu.cn/wiki/node_fixture', sourceType: 'wiki', nodeToken: 'node_fixture', title: 'Synthetic document' };

test('the actual client store discards wiki responses and errors from an old account', async t => {
  const previousWindow = globalThis.window;
  globalThis.window = { crypto: globalThis.crypto };
  t.after(() => { clearMocks(); if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; });
  for (const ok of [true, false]) {
    let finish, request;
    mockIPC((cmd, payload) => {
      assert.equal(cmd, 'vesivo_call'); request = payload.request;
      assert.equal(request.method, 'documents.resolveWiki');
      assert.deepEqual(request.params, { sourceUrl: resolution.sourceUrl, confirm: true });
      return new Promise(done => { finish = done; });
    });
    setActivePinia(createPinia());
    const client = useClientStore(); client.nativeAvailable = true;
    client.snapshot = { revision: 1,
      runtime: { externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } },
      connection: { profile: 'vesivo-owned-v1', independentStorageAccepted: true, accountAlias: 'account_fixture', identityState: 'verified', readReady: true },
    };
    const pending = client.call('documents.resolveWiki', { sourceUrl: resolution.sourceUrl, confirm: true });
    assert.equal(typeof request?.requestId, 'string');
    assert.deepEqual(client.pending, ['documents.resolveWiki']);
    client.snapshot = { ...client.snapshot, revision: 2, connection: { ...client.snapshot.connection, accountAlias: 'account_other' } };
    finish({ requestId: request.requestId, revision: 1, ok, ...(ok ? { data: resolution } : { error: { kind: 'permission', message: 'synthetic old-account detail' } }) });
    assert.equal(await pending, undefined);
    assert.equal(client.error, null);
    assert.deepEqual(client.pending, []);
    client.dispose();
  }
});
