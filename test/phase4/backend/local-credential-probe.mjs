/** One fixed loopback request proves a credential round trip, never real inference. */
import { createServer } from 'node:http';
import { createHash, timingSafeEqual } from 'node:crypto';
import { existsSync, lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { upgradeFixtureContext } from './upgrade-fixture.mjs';

const canonical = value => Array.isArray(value) ? value.map(canonical) : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])])) : value;
const digest = value => createHash('sha256').update(value).digest();
export function validateCredentialProbe({ method, path, authorization, body }, { key, model }) {
  const expected = { model, input: [{ role: 'user', content: 'Reply OK.' }], max_output_tokens: 128, stream: true, store: false };
  const authenticated = typeof authorization === 'string' && timingSafeEqual(digest(authorization), digest('Bearer ' + key));
  return { ok: method === 'POST' && path === '/v1/responses' && authenticated && JSON.stringify(canonical(body)) === JSON.stringify(canonical(expected)), authenticated };
}

export async function serveCredentialProbe(run, label) {
  if (!/^[a-z0-9][a-z0-9-]{0,63}$/.test(label ?? '')) throw Error('Use a simple probe label');
  const { dir, marker } = upgradeFixtureContext(run), keyFile = join(dir, 'probe-key.txt'), output = join(dir, 'credential-probe-' + label + '.json');
  if (existsSync(output)) throw Error('Preserve the previous probe receipt; choose a new label');
  const stat = lstatSync(keyFile);
  if (!stat.isFile() || stat.isSymbolicLink() || stat.nlink !== 1 || (stat.mode & 0o777) !== 0o600) throw Error('A private project-only probe key reference is required');
  const key = readFileSync(keyFile, 'utf8').trim();
  if (!key || key.length > 8192 || /[^\x20-\x7e]/.test(key)) throw Error('Invalid synthetic probe credential');
  const endpoint = new URL(marker.model.endpoint);
  if (endpoint.protocol !== 'http:' || endpoint.hostname !== '127.0.0.1' || endpoint.pathname !== '/v1' || endpoint.port !== '18082') throw Error('Unexpected fixture probe endpoint');
  let requests = 0, settled = false, timeout;
  return new Promise((resolvePromise, reject) => {
    const finish = (value, error) => {
      if (settled) return; settled = true; clearTimeout(timeout); process.off('SIGINT', stop); process.off('SIGTERM', stop);
      const receipt = { schemaVersion: 1, evidenceType: 'local_service_credential_probe', fixtureId: marker.fixtureId, label, requests, ...value, realModelAcceptance: false, keychainReadByProbe: false, rawBodyOrCredentialRetained: false, recordedAt: new Date().toISOString() };
      try { writeFileSync(output, JSON.stringify(receipt, null, 2) + '\n', { flag: 'wx', mode: 0o600 }); }
      catch (writeError) { server.close(); reject(writeError); return; }
      server.close(() => error ? reject(error) : resolvePromise(receipt));
    };
    const stop = () => finish({ ok: false, status: 'stopped' });
    const server = createServer(async (request, response) => {
      requests++; if (requests > 1 || settled) { response.writeHead(409); response.end(); return; }
      request.setTimeout(15000, () => request.destroy()); let bytes = 0, text = '', result = { ok: false, authenticated: false };
      try {
        for await (const chunk of request) { bytes += chunk.length; if (bytes > 4096) throw Error('Fixed probe request limit exceeded'); text += chunk; }
        result = validateCredentialProbe({ method: request.method, path: request.url, authorization: request.headers.authorization, body: JSON.parse(text) }, { key, model: marker.model.name });
      } catch { /* Never retain unexpected body text, headers or network errors. */ }
      response.writeHead(result.ok ? 200 : 400, { 'content-type': 'application/json' }); response.end(JSON.stringify(result.ok ? { status: 'completed', output: [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'OK' }] }], usage: { input_tokens: 1, output_tokens: 1, total_tokens: 2 } } : { error: 'Fixed synthetic credential probe refused' }));
      finish({ ...result, status: result.ok ? 'fixed_synthetic_probe_passed' : 'refused' });
    });
    server.on('error', () => finish({ ok: false, status: 'listener_unavailable' }, Error('Project loopback probe unavailable; no external service used')));
    server.listen(18082, '127.0.0.1', () => { timeout = setTimeout(() => finish({ ok: false, status: 'no_request_within_180_seconds' }), 180000); process.once('SIGINT', stop); process.once('SIGTERM', stop); });
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try { if (process.argv.length !== 4) throw Error(); const receipt = await serveCredentialProbe(process.argv[2], process.argv[3]); console.log(JSON.stringify(receipt)); if (!receipt.ok) process.exitCode = 1; }
  catch { console.error('Local credential probe did not complete. No real model, key export or prior receipt overwrite is implied.'); process.exitCode = 1; }
}
