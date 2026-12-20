import { cpSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, readlinkSync, rmSync, symlinkSync, unlinkSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { ROOT, hash } from './integrity.mjs';

const background = '.background/background.png';

function checkEntries(dir, expected) {
  const names = readdirSync(dir);
  if (names.length !== expected.length || expected.some(name => !names.includes(name))) {
    throw Error('Unexpected DMG directory contents');
  }
}

// Close the list of allowed files before, during and after packaging.
// Only Applications may link outside the volume. The caller verifies the signed app.
function volumeInventory(volume, kind, withLayout) {
  if (!['self-signed', 'developer-id'].includes(kind)) throw Error('Unsupported DMG distribution');
  const layout = withLayout ? ['.background', '.DS_Store'] : [];
  checkEntries(volume, ['Vesivo.app', 'Applications', ...layout]);
  const link = join(volume, 'Applications');
  if (!lstatSync(link).isSymbolicLink() || readlinkSync(link) !== '/Applications') throw Error('Invalid Applications link');
  if (!lstatSync(join(volume, 'Vesivo.app')).isDirectory()) throw Error('Invalid DMG app');
  if (!withLayout) return;
  const dir = join(volume, '.background');
  if (!lstatSync(dir).isDirectory()) throw Error('Invalid DMG background directory');
  checkEntries(dir, ['background.png']);
  return Object.fromEntries(['.DS_Store', background].map(name => {
    const path = join(volume, name), stat = lstatSync(path);
    if (!stat.isFile() || stat.nlink !== 1 || !stat.size || (stat.mode & 0o111)) throw Error('Invalid DMG file');
    return [name, hash(readFileSync(path))];
  }));
}

export function stageDmgVolume(volume, app) {
  mkdirSync(volume, { mode: 0o700 });
  cpSync(app, join(volume, 'Vesivo.app'), { recursive: true });
  symlinkSync('/Applications', join(volume, 'Applications'));
}

function runLayout(execute, mount, verify) {
  execute(verify ? 'verify-dmg-layout' : 'render-dmg-layout', '/usr/bin/swift', [
    '-module-cache-path', join(ROOT, '.local/clang-module-cache'), join(ROOT, 'tools/phase4/dmg.swift'),
    mount, verify ? '--verify' : '--render',
  ]);
}

export function createDmg(volume, dmg, kind, execute) {
  volumeInventory(volume, kind, false);
  const dir = dirname(dmg), mount = mkdtempSync(join(dir, 'layout-volume-'));
  const writable = join(dir, 'layout.dmg');
  execute('create-layout-image', '/usr/bin/hdiutil', [
    'create', '-srcfolder', volume, '-volname', 'Vesivo', '-format', 'UDRW', '-fs', 'HFS+', writable,
  ]);
  execute('mount-layout-image', '/usr/bin/hdiutil', [
    'attach', '-readwrite', '-nobrowse', '-noautoopen', '-mountpoint', mount, writable,
  ]);
  let hashes;
  try {
    if (lstatSync(mount).dev === lstatSync(dir).dev) throw Error('Missing DMG layout mount');
    runLayout(execute, mount, false);
    // The writable mount can acquire a local event log. Never ship it.
    rmSync(join(mount, '.fseventsd'), { recursive: true, force: true });
    hashes = volumeInventory(mount, kind, true);
  } finally {
    execute('detach-layout-image', '/usr/bin/hdiutil', ['detach', mount]);
  }
  execute('compress-dmg', '/usr/bin/hdiutil', ['convert', writable, '-format', 'UDZO', '-o', dmg]);
  unlinkSync(writable);
  return hashes;
}

export function verifyDmgVolume(mount, kind, expected, execute) {
  const actual = volumeInventory(mount, kind, true);
  if (!expected || Object.keys(actual).length !== Object.keys(expected).length ||
      Object.entries(actual).some(([name, digest]) => digest !== expected[name])) {
    throw Error('Mounted DMG layout differs from the staged files');
  }
  runLayout(execute, mount, true);
}
