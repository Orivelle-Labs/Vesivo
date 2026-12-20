import { syntheticRuntimeEnvironment } from '../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { FeishuCli, parseEnvelope, normalizeMessage, cliEnvironment, runProcess } from '../../src/cli/adapter.js';

const proc = (data, overrides = {}) => ({ stdout: JSON.stringify({ ok: true, identity: 'user', data }), stderr: '', exitCode: 0, ...overrides });
const rawMessage = () => ({ message_id: 'om_fixture', chat_id: 'oc_fixture', sender: { id: 'ou_self', sender_type: 'user', id_type: 'open_id' }, create_time: '1700000000123', update_time: '1700000000456', msg_type: 'text', body: { content: JSON.stringify({ text: 'fixture' }) } });
const adapter = runner => new FeishuCli({ binaryPath: '/project/lark-cli', configDir: '/project/test-data/external/v1/feishu/config', environment: syntheticRuntimeEnvironment('/project/test-data',{prepare:false}), configInstance: 'test', runner });

test('actual CLI success envelope differs from raw OpenAPI', () => {
  assert.equal(parseEnvelope(proc({ items: [] })).ok, true);
  assert.equal(parseEnvelope({ stdout: '{"code":0,"data":{}}', stderr: '', exitCode: 0 }).kind, 'protocol');
  assert.equal(parseEnvelope(proc({}, { stdout: '{"ok":true,"identity":"bot","data":{}}' })).ok, false);
});

test('typed failures are classified without copying token-bearing diagnostics', () => {
  const cases = [['authentication', 'expired_token', 'auth'], ['authorization', 'missing_scope', 'permission'], ['api', 'rate_limit', 'rate_limit'], ['network', 'timeout', 'network'], ['api', 'business_error', 'business'], ['internal', 'storage', 'process'], ['validation', 'invalid_argument', 'validation']];
  for (const [type, subtype, kind] of cases) {
    const result = parseEnvelope({ stdout: '', stderr: JSON.stringify({ ok: false, error: { type, subtype, message: 'SECRET bearer body', hint: 'SECRET', retry_after_seconds: 3, missing_scopes: ['im:chat:read'], code: 42 } }), exitCode: 3 });
    assert.equal(result.kind, kind);
    assert.equal(result.retryAfterMs, 3000);
    assert.deepEqual(result.missingScopes, ['im:chat:read']);
    assert.doesNotMatch(JSON.stringify(result), /SECRET/);
  }
});

test('dispatched writes with timeout, signal, network or invalid output remain uncertain', () => {
  for (const p of [proc({}, { timedOut: true }), proc({}, { signal: 'SIGTERM' }), proc({}, { stdout: 'partial' }), { stdout: '', stderr: JSON.stringify({ ok: false, error: { type: 'network', subtype: 'timeout' } }), exitCode: 4 }]) {
    assert.equal(parseEnvelope(p, { write: true }).resultUnknown, true);
  }
  assert.equal(parseEnvelope(proc({}, { spawnError: { code: 'ENOENT' } }), { write: true }).resultUnknown, false);
});

test('server failures and timeouts preserve unknown write outcomes while explicit rejections remain known', () => {
  const error = (type, subtype) => ({ stdout: '', stderr: JSON.stringify({ ok: false, identity: 'user', error: { type, subtype, code: 500 } }), exitCode: 1 });
  for (const [type, subtype] of [['api', 'server_error'], ['api', 'timeout'], ['network', 'server_error'], ['network', 'timeout']]) {
    const result = parseEnvelope(error(type, subtype), { write: true });
    assert.equal(result.resultUnknown, true, `${type}/${subtype} must be reconciled`);
    assert.equal(result.kind, type === 'api' ? 'business' : 'network');
    assert.equal(parseEnvelope(error(type, subtype)).resultUnknown, false, 'read failure cannot imply unknown send');
    assert.equal(parseEnvelope(error(type, subtype), { write: true, dryRun: true }).resultUnknown, false, 'dry-run does not dispatch writes');
  }
  for (const [type, subtype] of [['api', 'invalid_parameters'], ['api', 'quota_exceeded'], ['api', 'rate_limit'], ['authorization', 'missing_scope']]) {
    assert.equal(parseEnvelope(error(type, subtype), { write: true }).resultUnknown, false, `${type}/${subtype} is an explicit rejection`);
  }
});

test('message normalization retains millis and reply identity, not arbitrary raw body', () => {
  const raw = { ...rawMessage(), parent_id: 'om_parent', root_id: 'om_root', thread_id: 'omt_thread' };
  const m = normalizeMessage(raw);
  assert.equal(m.createTimeMs, 1700000000123);
  assert.equal(m.updateTimeMs, 1700000000456);
  assert.equal(m.parentId, 'om_parent');
  assert.equal(m.text, 'fixture');
  assert.equal(m.sender.idType, 'open_id');
  assert.throws(() => normalizeMessage({ ...raw, create_time: '2026-11-21 12:00:00' }));
  assert.throws(() => normalizeMessage({ ...raw, create_time: null }));
});

test('system messages preserve absent sender as null identity without inventing a user', async () => {
  const system = { ...rawMessage(), msg_type: 'system' };
  for (const sender of [undefined, null, {}, { id: '', sender_type: '' }, { id: ' ', sender_type: ' ' }]) {
    assert.deepEqual(normalizeMessage({ ...system, sender }).sender, { id: null, type: 'system' });
  }
  assert.deepEqual(normalizeMessage({ ...system, sender: { id: '', sender_type: 'unknown' } }).sender, { id: null, type: 'unknown' });
  assert.deepEqual(normalizeMessage({ ...system, sender: { id: 'ou_reported', sender_type: 'user' } }).sender, { id: 'ou_reported', type: 'user' });
  const cli = adapter(async () => proc({ items: [rawMessage(), { ...system, message_id: 'om_system', sender: null }], has_more: false }));
  const page = await cli.listMessages({ chatId: 'oc_fixture', startTimeSec: 1700000000, endTimeSec: 1700000010 });
  assert.equal(page.ok, true);
  assert.deepEqual(page.data.items[1].sender, { id: null, type: 'system' });
  assert.equal(page.data.items[1].createTimeMs, 1700000000123);
});

test('system sender allowance does not accept malformed fields or anonymous non-system messages', () => {
  for (const msg_type of ['text', 'image', 'system']) {
    for (const sender of [42, 'system', [], { id: 42, sender_type: 'system' }, { id: 'ou_self', sender_type: false }, { id: null, sender_type: 'system' }, { id: '', sender_type: null }]) {
      assert.throws(() => normalizeMessage({ ...rawMessage(), msg_type, sender }));
    }
  }
  for (const msg_type of ['text', 'image']) {
    for (const sender of [undefined, null, {}, { id: '', sender_type: 'user' }, { id: 'ou_self', sender_type: '' }, { id: ' ', sender_type: 'user' }]) {
      assert.throws(() => normalizeMessage({ ...rawMessage(), msg_type, sender }));
    }
  }
  assert.throws(() => normalizeMessage({ ...rawMessage(), msg_type: 'system', sender: null, create_time: null }));
  assert.throws(() => normalizeMessage({ ...rawMessage(), msg_type: 'system', sender: null, chat_id: 'other' }));
});

test('fixed chat listing explicitly selects p2p and preserves pagination', async () => {
  let call;
  const cli = adapter(async c => { call = c; return proc({ items: [{ chat_id: 'oc_one', chat_mode: 'p2p', p2p_target_type: 'user', p2p_target_id: 'ou_peer', name: 'Fixture' }], has_more: true, page_token: 'next' }); });
  const result = await cli.listChats({ chatType: 'p2p', pageToken: 'resume' });
  assert.deepEqual(result.data, { items: [{ chatId: 'oc_one', chatType: 'p2p', chatMode: 'p2p', p2pTargetType: 'user', p2pTargetId: 'ou_peer', name: 'Fixture' }], hasMore: true, nextPageToken: 'next' });
  assert.equal(call.args[call.args.indexOf('--as') + 1], 'user');
  assert.equal(JSON.parse(call.args[call.args.indexOf('--params') + 1]).types, 'p2p');
  assert.equal(call.env.LARKSUITE_CLI_CONFIG_DIR, '/project/test-data/external/v1/feishu/config');
});

test('recent mixed listing keeps server rank, peer metadata and the single continuation cursor', async () => {
  const cli=adapter(async ({args})=>{
    assert.equal(args[args.indexOf('--as')+1],'user');
    assert.deepEqual(JSON.parse(args[args.indexOf('--params')+1]),{types:'p2p,group',page_size:50,page_token:'more',sort_type:'ByActiveTimeDesc',user_id_type:'open_id'});
    return proc({items:[{chat_id:'oc_group',chat_mode:'group'},{chat_id:'oc_peer',chat_mode:'p2p',p2p_target_id:'ou_member',p2p_target_type:'user'}],has_more:true,page_token:'next'});
  });
  assert.equal((await cli.listChats({chatType:'all'})).kind,'validation');
  const r=await cli.listChats({chatType:'all',recent:true,pageToken:'more'});
  assert.deepEqual(r.data.items.map(c=>c.chatType),['group','p2p']);
  assert.equal(r.data.items[1].p2pTargetId,'ou_member');
  assert.equal(r.data.nextPageToken,'next');
});
test('user-only mute lookup matches requested group IDs, leaves invalid and missing states unknown', async () => {
  const calls=[];
  const cli=adapter(async c=>{
    calls.push(c);
    return proc({items:[{chat_id:'oc_b',is_muted:false,is_mute_at_all:true},{chat_id:'oc_not_requested',is_muted:true},
      {chat_id:'oc_a',is_muted:true},{chat_id:'oc_bad',is_muted:true}],invalid_id_list:[{id:'oc_bad'}]});
  });
  assert.equal((await cli.groupMuteStatus({chatIds:[]})).data.size,0);
  assert.equal((await cli.groupMuteStatus({chatIds:Array(101).fill('oc_a')})).kind,'validation');
  assert.equal((await cli.groupMuteStatus({chatIds:['ou_invalid']})).kind,'validation');
  const result=await cli.groupMuteStatus({chatIds:['oc_a','oc_a','oc_b','oc_unknown','oc_bad']});
  assert.equal(calls.length,1);
  assert.deepEqual(calls[0].args,['api','POST','/open-apis/im/v1/chat_user_setting/batch_get_mute_status','--as','user','--format','json','--data','-']);
  assert.deepEqual(JSON.parse(calls[0].input),{chat_ids:['oc_a','oc_b','oc_unknown','oc_bad']});
  assert.deepEqual(result.data,new Map([['oc_a',true],['oc_b',false]]));
  const invalid=adapter(async()=>proc({items:[{chat_id:'oc_a',is_muted:'false'}]}));
  assert.equal((await invalid.groupMuteStatus({chatIds:['oc_a']})).kind,'protocol');
});

test('chat listing rejects absent, unknown or request-incompatible chat modes', async () => {
  for (const chatType of ['p2p', 'group']) {
    for (const mode of [undefined, null, '', 'unknown', 'bot', {}, 1, ...(chatType === 'p2p' ? ['group', 'topic'] : ['p2p'])]) {
      const cli = adapter(async () => proc({ items: [{ chat_id: 'oc_fixture', ...(mode === undefined ? {} : { chat_mode: mode }) }], has_more: false }));
      assert.equal((await cli.listChats({ chatType })).kind, 'protocol', `${chatType} must reject mode ${JSON.stringify(mode)}`);
    }
  }
});

test('group listing preserves group and topic modes without relabeling them', async () => {
  let calls = 0;
  const cli = adapter(async () => { calls++; return proc({ items: [{ chat_id: 'oc_group', chat_mode: 'group' }, { chat_id: 'oc_topic', chat_mode: 'topic' }], has_more: false }); });
  const result = await cli.listChats({ chatType: 'group' });
  assert.deepEqual(result.data.items, [{ chatId: 'oc_group', chatType: 'group', chatMode: 'group' }, { chatId: 'oc_topic', chatType: 'group', chatMode: 'topic' }]);
  assert.equal(calls, 1, 'metadata preservation must not fetch contacts or chat details');
});

test('p2p metadata remains optional and untrusted peers are not labeled as human users', async () => {
  const peers = [
    { chat_id: 'oc_missing', chat_mode: 'p2p' },
    { chat_id: 'oc_bot', chat_mode: 'p2p', p2p_target_type: 'bot', p2p_target_id: 'cli_bot' },
    { chat_id: 'oc_unknown', chat_mode: 'p2p', p2p_target_type: 'future_peer_type', p2p_target_id: 'opaque_peer' },
    { chat_id: 'oc_empty', chat_mode: 'p2p', p2p_target_type: '', p2p_target_id: null },
  ];
  const cli = adapter(async () => proc({ items: peers, has_more: false }));
  const result = await cli.listChats({ chatType: 'p2p' });
  assert.equal(result.ok, true);
  assert.deepEqual(result.data.items, [
    { chatId: 'oc_missing', chatType: 'p2p', chatMode: 'p2p' },
    { chatId: 'oc_bot', chatType: 'p2p', chatMode: 'p2p', p2pTargetType: 'bot', p2pTargetId: 'cli_bot' },
    { chatId: 'oc_unknown', chatType: 'p2p', chatMode: 'p2p', p2pTargetType: 'future_peer_type', p2pTargetId: 'opaque_peer' },
    { chatId: 'oc_empty', chatType: 'p2p', chatMode: 'p2p' },
  ]);
  for (const value of [42, true, ['user'], {}]) {
    const malformed = adapter(async () => proc({ items: [{ chat_id: 'oc_bad', chat_mode: 'p2p', p2p_target_type: value }], has_more: false }));
    assert.equal((await malformed.listChats({ chatType: 'p2p' })).kind, 'protocol');
  }
});

test('history uses fixed raw endpoint, Unix seconds and no enrichment or auto-pagination', async () => {
  let call;
  const cli = adapter(async c => { call = c; return proc({ items: [rawMessage()], has_more: false }); });
  const result = await cli.listMessages({ chatId: 'oc_fixture', startTimeSec: 1700000000, endTimeSec: 1700000010, pageSize: 1 });
  assert.equal(result.data.items[0].createTimeMs, 1700000000123);
  assert.deepEqual(call.args.slice(0, 3), ['api', 'GET', '/open-apis/im/v1/messages']);
  assert.equal(JSON.parse(call.args[call.args.indexOf('--params') + 1]).start_time, '1700000000');
  assert.equal(call.args.includes('--page-all'), false);
});

test('complete page shape required; has_more without cursor is protocol failure', async () => {
  const cli = adapter(async () => proc({ items: [], has_more: true }));
  assert.equal((await cli.listChats({ chatType: 'group' })).kind, 'protocol');
});

test('out-of-scope messages cannot enter the selected chat history', async () => {
  const cli = adapter(async () => proc({ items: [{ ...rawMessage(), chat_id: 'oc_other' }], has_more: false }));
  assert.equal((await cli.listMessages({ chatId: 'oc_fixture', startTimeSec: 1700000000, endTimeSec: 1700000010 })).kind, 'protocol');
});

test('send and reply deliver exact dangerous-looking text via JSON stdin', async () => {
  const calls = [];
  const cli = adapter(async c => { calls.push(c); return proc(rawMessage()); });
  const text = '@/etc/passwd\n$(touch bad); `open x` "quotes" \\ --as bot\n中文';
  await cli.sendText({ chatId: 'oc_fixture', text, uuid: 'operation_1' });
  await cli.replyText({ messageId: 'om_parent', text, uuid: 'operation_2' });
  for (const call of calls) {
    assert.equal(call.args.includes(text), false);
    const body = JSON.parse(call.input);
    assert.equal(JSON.parse(body.content).text, text);
    assert.ok(body.uuid);
    assert.equal(call.args[call.args.indexOf('--data') + 1], '-');
    assert.equal(call.args[call.args.indexOf('--as') + 1], 'user');
  }
  assert.equal(JSON.parse(calls[1].input).reply_in_thread, false);
});

test('malformed successful write retains a validated receipt ID only for private reconciliation', async () => {
  for (const method of ['sendText', 'replyText']) {
    const options = method === 'sendText' ? { chatId: 'oc_fixture' } : { messageId: 'om_parent' };
    const result = await adapter(async () => proc({ message_id: 'om_received', chat_id: 'oc_fixture' }))[method]({ ...options, text: 'fixture', uuid: 'operation_1' });
    assert.equal(result.kind, 'protocol');
    assert.equal(result.resultUnknown, true);
    assert.equal(result.platformMessageId, 'om_received');
  }
  const invalid = await adapter(async () => proc({ message_id: 'om_a/../../private' })).sendText({ chatId: 'oc_fixture', text: 'fixture', uuid: 'operation_1' });
  assert.equal(invalid.platformMessageId, undefined);
  const error = await adapter(async () => ({ stdout: '', stderr: JSON.stringify({ ok: false, error: { type: 'api', subtype: 'server_error' }, data: { message_id: 'om_untrusted' } }), exitCode: 1 })).sendText({ chatId: 'oc_fixture', text: 'fixture', uuid: 'operation_1' });
  assert.equal(error.resultUnknown, true);
  assert.equal(error.platformMessageId, undefined);
});

test('inputs cannot introduce commands, destinations, files, thread writes or invalid UUIDs', async () => {
  let calls = 0;
  const cli = adapter(async () => { calls++; return proc({}); });
  assert.equal((await cli.sendText({ chatId: 'oc_a/../x', text: 'x', uuid: 'id' })).kind, 'validation');
  assert.equal((await cli.sendText({ chatId: 'oc_a', text: 'x', uuid: 'x'.repeat(51) })).kind, 'validation');
  assert.equal((await cli.replyText({ messageId: 'om_a', text: 'x', uuid: 'id', replyInThread: true })).kind, 'validation');
  assert.equal(calls, 0);
});

test('auth status bare contract and user_info bind actual user/app/tenant without tokens', async () => {
  const responses = [
    { stdout: JSON.stringify({ appId: 'cli_app', brand: 'feishu', identities: { user: { available: true, status: 'ready', openId: 'ou_self', scope: 'im:chat:read', refreshExpiresAt: '2026-12-01T00:00:00Z', accessToken: 'SECRET' } }, tokenType: 'bearer' }), stderr: '', exitCode: 0 },
    proc({ open_id: 'ou_self', tenant_key: 'tenant_test', email: 'SECRET' }),
  ];
  const result = await adapter(async () => responses.shift()).identify();
  assert.equal(result.data.tenantId, 'tenant_test');
  assert.equal(result.data.appId, 'cli_app');
  assert.equal(result.data.refreshTokenPresent, true);
  assert.doesNotMatch(JSON.stringify(result), /SECRET/);
});

test('a refreshable login uses one user API call and returns only renewed metadata from the same binding', async () => {
  const status = (state, appId = 'cli_app', openId = 'ou_self') => ({
    exitCode: 0, stderr: '', stdout: JSON.stringify({ appId, brand: 'feishu', tokenType: 'DPoP',
      identities: { user: { available: true, openId, status: state, scope: state === 'ready' ? 'im:chat:read' : 'offline_access',
        expiresAt: state === 'ready' ? 'new' : 'old', refreshExpiresAt: state + '-refresh', accessToken: 'SECRET' } } }),
  });
  for (const [renewed, expected] of [
    [status('ready'), 'success'], [status('needs_refresh'), 'auth'],
    [status('ready', 'cli_other'), 'protocol'], [status('ready', 'cli_app', 'ou_other'), 'protocol'],
  ]) {
    const calls = [], responses = [status('needs_refresh'), proc({ open_id: 'ou_self', tenant_key: 'tenant_test' }), renewed];
    const result = await adapter(async ({ args }) => { calls.push(args); return responses.shift(); }).identify();
    assert.deepEqual(calls, [['auth', 'status', '--json'], ['api', 'GET', '/open-apis/authen/v1/user_info', '--as', 'user', '--format', 'json'], ['auth', 'status', '--json']]);
    assert.equal(result.kind, expected);
    if (expected === 'success') {
      assert.equal(result.data.accessExpiresAt, 'new');
      assert.equal(result.data.refreshExpiresAt, 'ready-refresh');
      assert.deepEqual(result.data.scopes, ['im:chat:read']);
    }
    assert.doesNotMatch(JSON.stringify(result), /SECRET/);
  }
});

test('identity mismatch cannot bind another user or omit a tenant', async () => {
  const status = { stdout: JSON.stringify({ appId: 'cli_app', brand: 'feishu', identities: { user: { available: true, status: 'ready', openId: 'ou_self' } } }), stderr: '', exitCode: 0 };
  for (const payload of [{ open_id: 'ou_other', tenant_key: 'tenant_test' }, { open_id: 'ou_self' }]) {
    const responses = [status, proc(payload)];
    assert.equal((await adapter(async () => responses.shift()).identify()).kind, 'protocol');
  }
});

test('dry-run requires actual dry_run marker and leaves input unchanged', async () => {
  const normal = adapter(async () => proc(rawMessage()));
  assert.equal((await normal.sendText({ chatId: 'oc_fixture', text: 'fixture', uuid: 'dry_1', dryRun: true })).kind, 'protocol');
  const dry = adapter(async c => proc({ api: [{ body: JSON.parse(c.input) }] }, { stdout: JSON.stringify({ ok: true, identity: 'user', dry_run: true, data: { preview: true } }) }));
  const result = await dry.sendText({ chatId: 'oc_fixture', text: 'fixture', uuid: 'dry_1', dryRun: true });
  assert.equal(result.meta.dryRun, true);
});

test('environment cannot inherit unrelated account, profile or workspace routing', () => {
  const env = cliEnvironment('/project/test-data/external/v1/feishu/config', { ...syntheticRuntimeEnvironment('/project/test-data',{prepare:false}), PATH: '/host-bin', OPENCLAW_HOME: '/other', LARKSUITE_CLI_PROFILE: 'other', FEISHU_APP_ID: 'other', LARKSUITE_CLI_CONFIG_DIR: '/other' });
  assert.equal(env.HOME,'/project/test-data/external/v1/feishu/home');assert.equal(env.PATH,'/usr/bin:/bin');assert.equal(env.LARKSUITE_CLI_CONFIG_DIR,'/project/test-data/external/v1/feishu/config');assert.doesNotMatch(JSON.stringify(env),/host-bin|\/other/);
});

test('process runner preserves UTF8 stdin, rejects output overflow and terminates stalls', async () => {
  const opts = { binaryPath: process.execPath, cwd: process.cwd(), env: process.env, timeoutMs: 3000, maxOutputBytes: 1024 };
  const input = '中文\n$() `x`';
  const normal = await runProcess({ ...opts, args: ['-e', 'process.stdin.pipe(process.stdout)'], input });
  assert.equal(normal.stdout, input);
  assert.equal(normal.exitCode, 0);
  const split = await runProcess({ ...opts, args: ['-e', 'const b=Buffer.from("中文🙂"); let i=0; const t=setInterval(()=>{if(i<b.length)process.stdout.write(b.subarray(i,i+1));if(++i>=b.length)clearInterval(t);},2)'] });
  assert.equal(split.stdout, '中文🙂');
  const overflow = await runProcess({ ...opts, args: ['-e', 'process.stdout.write("x".repeat(2048))'] });
  assert.equal(overflow.outputLimit, true);
  const timeout = await runProcess({ ...opts, timeoutMs: 50, args: ['-e', 'setInterval(()=>{},1000)'] });
  assert.equal(timeout.timedOut, true);
});
