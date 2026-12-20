// Prepare only the approved v5 payload. The signed worker and its hash are
// added by the build step before the host embeds the final manifest.
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { getArchive } from './locked-archive.mjs';
import { ROOT, assertPreparedResources, hash, readJSON } from '../phase4/integrity.mjs';

const cache = join(ROOT, '.local/assets');
const resources = join(ROOT, 'src-tauri/resources');
const cli = readJSON(join(ROOT, 'config/cli-lock.json'));
mkdirSync(cache, { recursive: true, mode: 0o700 });
const archive = await getArchive(cache, 'lark-cli.tar.gz', cli.artifact);
const staged = mkdtempSync(join(cache, 'v5-'));
try {
  for (const dir of ['cli', 'licenses']) mkdirSync(join(staged, dir));
  const extract = (name, target) => {
    const bytes = execFileSync('/usr/bin/tar', ['-xOf', archive, name], { maxBuffer: 128 * 1024 * 1024 });
    if (!bytes.length) throw Error('Missing CLI archive member');
    writeFileSync(join(staged, target), bytes, { flag: 'wx' });
    return hash(bytes);
  };
  const cliHash = extract('lark-cli', 'cli/lark-cli');
  if (cliHash !== cli.binary.sha256) throw Error('CLI binary checksum mismatch');
  chmodSync(join(staged, 'cli/lark-cli'), 0o755);
  const licenseHash = extract('LICENSE', 'licenses/lark-cli-LICENSE');
  const lucide = join(ROOT, 'client/licenses/lucide.LICENSE');
  copyFileSync(lucide, join(staged, 'licenses/lucide-LICENSE'));
  const manifest = {
    schemaVersion: 5, phase: 4, cliVersion: cli.version,
    files: [
      { path: 'cli/lark-cli', sha256: cliHash, executable: true },
      { path: 'licenses/lark-cli-LICENSE', sha256: licenseHash },
      { path: 'licenses/lucide-LICENSE', sha256: hash(readFileSync(lucide)) },
    ],
  };
  writeFileSync(join(staged, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
  assertPreparedResources(staged);
  rmSync(resources, { recursive: true, force: true });
  renameSync(staged, resources);
  console.log(JSON.stringify({ verified: true, architecture: 'arm64', schemaVersion: 5, files: manifest.files.length, cliVersion: cli.version }));
} finally {
  rmSync(staged, { recursive: true, force: true });
}
