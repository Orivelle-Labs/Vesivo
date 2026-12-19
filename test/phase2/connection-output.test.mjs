import { syntheticRuntimeEnvironment } from '../phase4/backend/owned-runtime-fixture.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const productRoot = process.env.VESIVO_TEST_PRODUCT_ROOT ?? fileURLToPath(new URL('../../', import.meta.url));
const { ConnectionDriver, officialAuthorizationURL, parseLoginResult, READ_SCOPES } = await import(pathToFileURL(resolve(productRoot, 'src/client/connection.mjs')));
const { parseEnvelope } = await import(pathToFileURL(resolve(productRoot, 'src/cli/adapter.js')));
const processResult = (output, exitCode = 0, extra = {}) => ({ stdout: JSON.stringify(output), stderr: '', exitCode, ...extra });
const completion = { event: 'authorization_complete', user_open_id: 'ou_fixture_owner', user_name: '合成本人', granted: ['im:chat:read', 'offline_access'], missing: ['im:message.group_msg:get_as_user'], refresh_token_issued: true, expires_at: '2026-11-24T00:00:00Z' };

test('OAuth no-wait output is parsed separately and arbitrary hint commands are ignored', () => {
  const p = parseLoginResult(processResult({ verification_url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=SYNTHETIC', device_code: 'synthetic-device-only', expires_in: 600, hint: 'run arbitrary-command or open https://example.invalid' }));
  assert.equal(p.ok, true); assert.equal(p.type, 'pending');
  assert.equal(p.expiresIn, 600); assert.equal(p.hint, undefined);
  assert.equal(parseEnvelope(processResult({ verification_url: p.url, device_code: p.deviceCode, expires_in: 600 })).ok, false);
});

test('bare authorization_complete with partial scopes and exit 3 retains a successful本人 login', () => {
  const parsed = parseLoginResult(processResult(completion, 3));
  assert.equal(parsed.ok, true); assert.equal(parsed.type, 'complete');
  assert.deepEqual(parsed.granted, completion.granted); assert.deepEqual(parsed.missing, completion.missing);
  assert.equal(parsed.refreshIssued, true);
  assert.equal(parseEnvelope(processResult(completion, 3)).ok, false);
  assert.equal(parseEnvelope(processResult(completion)).ok, false);
});

test('OAuth exceptions do not relax malformed or failed process outputs into success', () => {
  for (const p of [processResult(completion, 1), processResult({ ...completion, granted: 'im:chat:read' }), processResult({ ...completion, user_open_id: 'bot' }), processResult({ ...completion, missing: [null] }), processResult({ ...completion, granted: ['arbitrary scope with spaces'] }), processResult(completion, 0, { timedOut: true }), processResult(completion, 0, { aborted: true }), { stdout: '{', stderr: 'raw secret diagnostic', exitCode: 0 }]) {
    const result = parseLoginResult(p); assert.equal(result.ok, false); assert.doesNotMatch(JSON.stringify(result), /raw secret diagnostic/);
  }
});

test('structured CLI login errors on stderr preserve safe network, expiry, policy, storage and DPoP categories', () => {
  for (const [error, kind] of [[{ type: 'network', subtype: 'network_timeout' }, 'network'], [{ type: 'authentication', subtype: 'token_expired' }, 'expired'], [{ type: 'policy', subtype: 'access_denied' }, 'permission'], [{ type: 'internal', subtype: 'storage' }, 'storage'], [{ type: 'authentication', subtype: 'dpop_key_missing' }, 'auth']]) {
    const result = parseLoginResult({ stdout: '', stderr: JSON.stringify({ ok: false, error: { ...error, message: 'SYNTHETIC_DIAGNOSTIC_NOT_FOR_GUI' } }), exitCode: 3 });
    assert.equal(result.ok, false); assert.equal(result.kind, kind);
    assert.doesNotMatch(JSON.stringify(result), /SYNTHETIC_DIAGNOSTIC_NOT_FOR_GUI/);
    if (error.subtype === 'dpop_key_missing') assert.equal(result.subtype, 'dpop_key_missing');
  }
});

test('browser handoff requires official HTTPS origins and excludes credentials, fragments and other URL schemes', () => {
  assert.ok(officialAuthorizationURL('https://open.feishu.cn/page/cli?user_code=SYNTHETIC&lpv=1.0.100&ocv=1.0.100&from=cli'));
  for (const url of ['http://open.feishu.cn/page/cli', 'https://open.feishu.cn.evil.invalid/page/cli', 'https://evil.invalid/page/cli', 'https://user:pass@open.feishu.cn/page/cli', 'https://open.feishu.cn/page/cli#redirect', 'https://open.feishu.cn:8443/page/cli', 'https://open.feishu.cn/unrelated', 'file:///tmp/config', 'javascript:alert(1)']) assert.equal(officialAuthorizationURL(url), null);
  const output = { verification_url: 'https://evil.invalid/verify', device_code: 'synthetic-device-only', expires_in: 600 };
  assert.equal(parseLoginResult(processResult(output)).ok, false);
});

test('connection driver requests only fixed read scopes and only the managed binary/config directory', async () => {
  const calls = [];
  const runner = async params => { calls.push(params); return calls.length === 1 ? processResult({ verification_url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=SYNTHETIC', device_code: 'synthetic-device-only', expires_in: 600 }) : processResult(completion, 3); };
  const driver = new ConnectionDriver({ cliPath: '/synthetic-managed/lark-cli', configDir: '/project/test-data/external/v1/feishu/config', environment: syntheticRuntimeEnvironment('/project/test-data',{prepare:false}), runner });
  driver.configuredDpop=()=>'required'; await driver.beginLogin(); await driver.completeLogin('synthetic-device-only');
  assert.deepEqual(calls[0].args, ['auth', 'login', '--no-wait', '--json', '--scope', READ_SCOPES.join(' ')]);
  assert.deepEqual(calls[1].args, ['auth', 'login', '--device-code', 'synthetic-device-only', '--json']);
  assert.equal(calls[0].binaryPath, '/synthetic-managed/lark-cli');
  assert.equal(calls[0].env.LARKSUITE_CLI_CONFIG_DIR, '/project/test-data/external/v1/feishu/config');
  assert.equal(READ_SCOPES.includes('im:message.send_as_user'), false);
});
