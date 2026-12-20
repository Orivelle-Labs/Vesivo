import { createHash } from 'node:crypto';
import { readFile, writeFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';

const digest = data => createHash('sha256').update(data).digest('hex');
export async function getArchive(cache, name, lock) {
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
