import { createHash } from 'node:crypto';
import { readFile, writeFile, mkdir, copyFile, chmod, rm, readdir, lstat } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve, join, relative } from 'node:path';
import { spawnSync } from 'node:child_process';

const root = fileURLToPath(new URL('../../', import.meta.url));
const cache = join(root, '.local/assets');
const resources = join(root, 'src-tauri/resources');
const phase3 = process.argv.includes('--phase3');
const digest = data => createHash('sha256').update(data).digest('hex');
const readJSON = async p => JSON.parse(await readFile(p, 'utf8'));
const runtime = await readJSON(join(root, 'config/runtime-lock.json'));
const cli = await readJSON(join(root, 'config/cli-lock.json'));
await mkdir(cache, {recursive:true,mode:0o700});

async function getArchive(name, lock) {
  const path = join(cache, name);
  let data;
  try { data = await readFile(path); } catch {}
  if (!data || digest(data) !== lock.sha256) {
    const url = new URL(lock.url);
    if (url.protocol !== 'https:' || !['nodejs.org','github.com'].includes(url.hostname)) throw Error('Unapproved asset source');
    const result = spawnSync('/usr/bin/curl', ['--fail','--location','--proto','=https','--silent','--show-error','--max-time','180',lock.url,'--output',path+'.pending'], {stdio:'inherit'});
    if (result.status !== 0) throw Error('Asset download failed');
    data = await readFile(path+'.pending');
    if (digest(data) !== lock.sha256) { await rm(path+'.pending', {force:true}); throw Error('Archive checksum mismatch'); }
    await writeFile(path, data, {mode:0o600});
    await rm(path+'.pending', {force:true});
  }
  if (digest(data) !== lock.sha256) throw Error('Archive checksum mismatch');
  return path;
}
const nodeArchive = await getArchive('node.tar.gz', runtime.artifact);
const cliArchive = await getArchive('lark-cli.tar.gz', cli.artifact);
const extract = join(cache, 'extracted');
await mkdir(extract, {recursive:true});
for (const archive of [nodeArchive, cliArchive]) {
  const result = spawnSync('/usr/bin/tar', ['-xzf',archive,'-C',extract], {stdio:'inherit'});
  if (result.status !== 0) throw Error('Verified archive extraction failed');
}
const nodeSource = join(extract,`node-v${runtime.version}-darwin-arm64/bin/node`);
async function locateCLI(dir) {
  for (const e of await readdir(dir, {withFileTypes:true})) {
    const p = join(dir,e.name);
    if (e.isFile() && e.name === 'lark-cli') return p;
    if (e.isDirectory() && !e.name.startsWith('node-')) { const found=await locateCLI(p); if(found) return found; }
  }
}
const cliSource = await locateCLI(extract);
const nodeSha = digest(await readFile(nodeSource));
if (runtime.binary.sha256 !== nodeSha) throw Error(`Node binary is not locked: ${nodeSha}`);
if (!cliSource || digest(await readFile(cliSource)) !== cli.binary.sha256) throw Error('CLI binary checksum mismatch');
await rm(resources, {recursive:true,force:true});
for(const dir of ['runtime','cli','worker/config','licenses']) await mkdir(join(resources,dir), {recursive:true});
await copyFile(nodeSource, join(resources,'runtime/node'));
await copyFile(cliSource, join(resources,'cli/lark-cli'));
for(const p of ['runtime/node','cli/lark-cli']) await chmod(join(resources,p),0o755);
await copyFile(join(extract,`node-v${runtime.version}-darwin-arm64/LICENSE`),join(resources,'licenses/node-LICENSE'));
// The locked CLI repository declares MIT; bundle its unmodified license from the pinned source.
const cliLicense = 'MIT License\n\nCopyright (c) 2026 Lark Technologies Pte. Ltd.\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.\n';
await writeFile(join(resources,'licenses/lark-cli-LICENSE'),cliLicense);
await copyFile(join(root,'client/licenses/lucide.LICENSE'),join(resources,'licenses/lucide-LICENSE'));
await writeFile(join(resources,'worker/package.json'), JSON.stringify({private:true,type:'module',engines:{node:runtime.version}})+'\n');
async function copyTree(source, dest) {
  await mkdir(dest,{recursive:true});
  for(const e of await readdir(source,{withFileTypes:true})) {
    const s=join(source,e.name),d=join(dest,e.name);
    if(e.isSymbolicLink()) throw Error('Runtime source cannot be a symlink');
    if(e.isDirectory()) await copyTree(s,d);
    else if(e.name.endsWith('.js') || e.name.endsWith('.mjs')) await copyFile(s,d);
  }
}
if (phase3) {
  const review = await readJSON(join(root, 'config/phase3-assets.json'));
  if(review.schemaVersion!==1||review.phase!==3||!Array.isArray(review.reviewedSources)||new Set(review.reviewedSources).size!==review.reviewedSources.length)throw Error('Phase-three asset review is missing');
  for(const path of review.reviewedSources){
    if(!/^src\/(?:[a-z-]+\/)*[a-z-]+\.(?:mjs|js)$/.test(path))throw Error('Unreviewed runtime source path');
    let source=root;for(const part of path.split('/')){source=join(source,part);if((await lstat(source)).isSymbolicLink())throw Error('Runtime source cannot be a symlink');}
    const target=join(resources,'worker',path);await mkdir(resolve(target,'..'),{recursive:true});await copyFile(source,target);
  }
  await copyFile(join(root,'config/phase3-assets.json'),join(resources,'worker/config/phase3-assets.json'));
} else {
  await copyTree(join(root,'src'),join(resources,'worker/src'));
  // Historical phase-two packaging retains its explicit write exclusion.
  await rm(join(resources,'worker/src/messages/send-service.js'),{force:true});
}
for (const name of ['cli-lock.json','runtime-lock.json']) await copyFile(join(root,'config',name),join(resources,'worker/config',name));
const files=[];
async function walk(dir) {
  for(const e of (await readdir(dir,{withFileTypes:true})).sort((a,b)=>a.name.localeCompare(b.name))) {
    const p=join(dir,e.name);
    if(e.isDirectory()) await walk(p);
    else { if(!(await lstat(p)).isFile()) throw Error('Resource must be regular'); const path=relative(resources,p).split('\\').join('/'); files.push({path,sha256:digest(await readFile(p)),...(['runtime/node','cli/lark-cli'].includes(path)?{executable:true}:{})}); }
  }
}
await walk(resources);
await writeFile(join(resources,'manifest.json'),JSON.stringify({schemaVersion:phase3?2:1,...(phase3?{phase:3}:{}),nodeVersion:'v'+runtime.version,cliVersion:cli.version,files},null,2)+'\n');
console.log(JSON.stringify({verified:true,phase:phase3?3:2,architecture:'arm64',files:files.length,nodeVersion:runtime.version,cliVersion:cli.version}));
