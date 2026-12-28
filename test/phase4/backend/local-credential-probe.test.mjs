import test from 'node:test';
import assert from 'node:assert/strict';
import { validateCredentialProbe } from './local-credential-probe.mjs';
const options = { key: 'synthetic-test-key-not-a-real-provider-key', model: 'synthetic-upgrade-retained-api' };
const request = () => ({ method: 'POST', path: '/v1/responses', authorization: 'Bearer ' + options.key, body: { model: options.model, input: [{ role: 'user', content: 'Reply OK.' }], stream: true, store: false } });
test('the credential probe accepts exactly the existing native fixed-test request', () => {
  assert.deepEqual(validateCredentialProbe(request(), options), { ok: true, authenticated: true });
  const wrong = request(); wrong.authorization = 'Bearer wrong-synthetic-key'; assert.equal(validateCredentialProbe(wrong, options).ok, false);
});
test('the loopback credential probe refuses task inference, tools and extra fields instead of impersonating a real model path', () => {
  for (const mutate of [r => r.body.input[0].content = 'Private task text is not permitted here', r => r.body.tools = [], r => r.body.max_output_tokens = 128, r => r.body.max_output_tokens = 2048, r => r.path = '/other-route', r => r.body.extra = true]) { const r = request(); mutate(r); assert.equal(validateCredentialProbe(r, options).ok, false); }
});
