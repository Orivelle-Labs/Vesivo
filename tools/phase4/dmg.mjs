import { cpSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, readlinkSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { ROOT, hash } from './integrity.mjs';

const background = '.background/background.png';
const guide = '使用与恢复.md';
const install = '安装 Vesivo.txt';
const signature = '签名信息.txt';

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
  const files = kind === 'self-signed' ? [install, signature, guide] : [install, guide];
  const layout = withLayout ? ['.background', '.DS_Store'] : [];
  checkEntries(volume, ['Vesivo.app', 'Applications', ...layout, ...files]);
  const link = join(volume, 'Applications');
  if (!lstatSync(link).isSymbolicLink() || readlinkSync(link) !== '/Applications') throw Error('Invalid Applications link');
  if (!lstatSync(join(volume, 'Vesivo.app')).isDirectory()) throw Error('Invalid DMG app');
  if (withLayout) {
    const dir = join(volume, '.background');
    if (!lstatSync(dir).isDirectory()) throw Error('Invalid DMG background directory');
    checkEntries(dir, ['background.png']);
    files.push('.DS_Store', background);
  }
  return Object.fromEntries(files.map(name => {
    const path = join(volume, name), stat = lstatSync(path);
    if (!stat.isFile() || stat.nlink !== 1 || !stat.size || (stat.mode & 0o111)) throw Error('Invalid DMG file');
    return [name, hash(readFileSync(path))];
  }));
}

export function stageDmgVolume(volume, app, kind, signatureText) {
  mkdirSync(volume, { mode: 0o700 });
  cpSync(app, join(volume, 'Vesivo.app'), { recursive: true });
  symlinkSync('/Applications', join(volume, 'Applications'));
  cpSync(join(ROOT, 'docs/phase4/user/guide.md'), join(volume, guide));
  if (kind === 'self-signed') writeFileSync(join(volume, signature), signatureText);
  const notice = kind === 'self-signed'
    ? '本包使用 Vesivo 自签名证书，未经过 Apple 公证。请先核对来源与「签名信息.txt」。\n'
    : '';
  writeFileSync(join(volume, install), 'Vesivo · 万事纷至，一苇从容。\n\n' + notice +
    '升级前请先暂停、备份并完全退出旧版。\n将 Vesivo 拖到右侧的「应用程序」（Applications）文件夹，再从「应用程序」打开 Vesivo。\n' +
    '保留系统保护，不删除隔离属性或安装全局信任证书。详见「使用与恢复.md」。\n');
}

function runLayout(execute, mount, kind, verify) {
  execute(verify ? 'verify-dmg-layout' : 'render-dmg-layout', '/usr/bin/swift', [
    '-module-cache-path', join(ROOT, '.local/clang-module-cache'), join(ROOT, 'tools/phase4/dmg.swift'),
    mount, verify ? '--verify' : join(ROOT, 'client/assets/vesivo-mark.svg'), kind,
  ]);
}

export function createDmg(volume, dmg, kind, execute) {
  const documents = volumeInventory(volume, kind, false);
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
    runLayout(execute, mount, kind, false);
    // The writable mount can acquire a local event log. Never ship it.
    rmSync(join(mount, '.fseventsd'), { recursive: true, force: true });
    hashes = volumeInventory(mount, kind, true);
    for (const [name, digest] of Object.entries(documents)) {
      if (hashes[name] !== digest) throw Error('DMG documentation changed');
    }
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
    throw Error('Mounted DMG layout or documentation differs from the staged files');
  }
  runLayout(execute, mount, kind, true);
}
