// Re-render the existing code-native symbol at native Retina sizes. No downloads.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const source = join(root, 'src-tauri/icons/vesivo.svg');
const cache = join(root, '.local/icon-generation');
const temporary = join(root, '.local/tmp');
mkdirSync(cache, { recursive: true, mode: 0o700 });
mkdirSync(temporary, { recursive: true, mode: 0o700 });
const output = mkdtempSync(join(cache, 'build-'));
const env = { ...process.env, TMPDIR: temporary };
const sizes = [16, 32, 64, 128, 256, 512, 1024];
const cli = join(root, 'node_modules/@tauri-apps/cli/tauri.js');
execFileSync(process.execPath, [
  cli, 'icon', source, '--output', output,
  ...sizes.flatMap(size => ['--png', String(size)]),
], { cwd: root, env, stdio: 'inherit' });
// The pinned Tauri renderer also writes native ICNS representations directly.
// Other default platform icons remain only in this ignored staging directory.
const native = join(output, 'native');
execFileSync(process.execPath, [cli, 'icon', source, '--output', native], { cwd: root, env, stdio: 'inherit' });
const png = join(root, 'src-tauri/icons/icon-1024.png');
const icns = join(root, 'src-tauri/icons/Vesivo.icns');
copyFileSync(join(output, '1024x1024.png'), png);
copyFileSync(join(native, 'icon.icns'), icns);
const digest = path => createHash('sha256').update(readFileSync(path)).digest('hex');
process.stdout.write(JSON.stringify({ source: 'src-tauri/icons/vesivo.svg', sourceSha256: digest(source), pngSha256: digest(png), icnsSha256: digest(icns), sizes }, null, 2) + '\n');
