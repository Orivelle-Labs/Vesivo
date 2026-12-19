import test from 'node:test';
import assert from 'node:assert/strict';
import { createWikiSourceResolver } from '../../../client/agent.ts';

const WIKI = 'https://fixture.feishu.cn/wiki/node_fixture';
const resolution = { documentId: 'doc_actual_token', sourceUrl: WIKI, sourceType: 'wiki', nodeToken: 'node_fixture', title: 'Synthetic document' };
function deferred() { let resolve; const promise = new Promise(done => { resolve = done; }); return { promise, resolve }; }
function fixture() {
  const state = { open: true, accountAlias: 'account_fixture', chatId: 'oc_fixture', links: WIKI + '?share=fixture' };
  return { state, resolver: createWikiSourceResolver(() => state) };
}

test('explicit resolution passes only the canonical wiki URL and a live result predicate', async () => {
  const f = fixture();
  const result = await f.resolver.resolve(async (sourceUrl, isCurrent) => {
    assert.equal(sourceUrl, WIKI);
    assert.equal(isCurrent(), true);
    return resolution;
  });
  assert.deepEqual(result, resolution);
});

test('editing links, switching account or switching target rejects an already pending response', async t => {
  for (const [name, change] of [
    ['edited link', state => { state.links = 'https://fixture.feishu.cn/wiki/node_other'; }],
    ['edited sharing parameters', state => { state.links = WIKI + '?share=changed'; }],
    ['changed account', state => { state.accountAlias = 'account_other'; }],
    ['changed target', state => { state.chatId = 'oc_other'; }],
  ]) await t.test(name, async () => {
    const f = fixture(), pending = deferred(); let accepts;
    const operation = f.resolver.resolve(async (_, isCurrent) => { accepts = isCurrent; return pending.promise; });
    change(f.state);
    assert.equal(accepts(), false);
    pending.resolve(resolution);
    assert.equal(await operation, null);
  });
});

test('closing and reopening the same draft cannot reuse its old response or review generation', async () => {
  const f = fixture(), pending = deferred();
  const operation = f.resolver.resolve(async () => pending.promise), revision = f.resolver.revision;
  f.state.open = false; f.resolver.invalidate(); f.state.open = true;
  assert.notEqual(f.resolver.revision, revision);
  pending.resolve(resolution);
  assert.equal(await operation, null);
});

test('a second explicit request supersedes an older response for the same link', async () => {
  const f = fixture(), first = deferred(), second = deferred();
  const old = f.resolver.resolve(async () => first.promise);
  const latest = f.resolver.resolve(async () => second.promise);
  second.resolve({ ...resolution, documentId: 'doc_latest_token' });
  assert.equal((await latest).documentId, 'doc_latest_token');
  first.resolve(resolution);
  assert.equal(await old, null);
});

test('closed or unbound drafts never invoke a resolver and stale failures are ignored', async () => {
  const f = fixture();
  f.state.open = false;
  assert.equal(await f.resolver.resolve(async () => assert.fail('closed draft must not request')), null);
  f.state.open = true; f.state.accountAlias = null;
  assert.equal(await f.resolver.resolve(async () => assert.fail('unbound draft must not request')), null);
  f.state.accountAlias = 'account_fixture';
  const pending = deferred();
  const operation = f.resolver.resolve(async () => { await pending.promise; throw new Error('synthetic private diagnostic'); });
  f.resolver.invalidate(); pending.resolve();
  assert.equal(await operation, null);
});
