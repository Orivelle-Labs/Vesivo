// Keep v4 assets for compatibility with the original installer. Never run
// anything from this archive, even to check its version or determine readiness.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
const load = path => readFileSync(new URL('../../' + path, import.meta.url));
const reviewed = JSON.parse(load('config/transition-v4.json'));
const files = ['config/phase3-assets.json','config/cli-lock.json','config/runtime-lock.json',
  ...JSON.parse(load('config/phase3-assets.json')).reviewedSources];
if (new Set(files).size !== Object.keys(reviewed.files).length ||
    files.some(path => !Object.hasOwn(reviewed.files,path) ||
      createHash('sha256').update(load(path)).digest('hex') !== reviewed.files[path])) {
  throw Error('Frozen v4 compatibility resources differ from the transition baseline');
}
process.argv.push('--phase3');
await import('../phase2/prepare-assets.mjs');
