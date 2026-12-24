import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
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

function createLayoutImage(volume, dir, kind, execute) {
  for (let attempt = 1; ; attempt++) {
    volumeInventory(volume, kind, false);
    // A failed create can leave a partial image. Never overwrite or mount it.
    const writable = join(dir, `layout-${randomUUID()}.dmg`);
    try {
      execute('create-layout-image', '/usr/bin/hdiutil', [
        'create', '-srcfolder', volume, '-volname', 'Vesivo', '-format', 'UDRW', '-fs', 'HFS+', writable,
      ]);
      return writable;
    } catch (error) {
      const lastLine = String(error.stderr ?? '').trim().split('\n').at(-1);
      if (attempt >= 3 || error.status !== 1 || lastLine !== 'hdiutil: create failed - Resource busy') throw error;
      console.warn(`hdiutil create reported Resource busy. Retrying in ${attempt}s (attempt ${attempt + 1}/3).`);
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, attempt * 1000);
    }
  }
}

// hdiutil can unmount the filesystem and then report a busy eject. Capture
// the attachment from the successful attach, never from a later error string.
function rememberAttachment(output, image, mount, directory, mounted, stat) {
  try {
    const rows = String(output?.stdout ?? output ?? '').split(/\r?\n/).map(line => line.split('\t'));
    const matches = rows.filter(row => row[2] === mount);
    if (matches.length !== 1) return;
    const slice = matches[0][0].trim();
    const disk = /^(\/dev\/disk\d+)(?:s\d+)*$/.exec(slice)?.[1];
    if (!disk || !rows.some(row => row[0].trim() === disk)) return;
    const file = stat(image), device = stat(disk), partition = stat(slice);
    if (!file.isFile() || !device.isBlockDevice() || !partition.isBlockDevice() ||
        partition.rdev !== mounted.dev) return;
    return {image, directory, file, disk, slice, device, partition, mounted:{dev:mounted.dev, ino:mounted.ino}};
  } catch {
    // Without a binding we can do the first path-based detach, never a retry.
  }
}

function attachedImages() {
  // Do not pass the system-wide list of image paths to a release log.
  const options = {stdio:['pipe','pipe','ignore'], timeout:5000, maxBuffer:4*1024*1024};
  const input = execFileSync('/usr/bin/hdiutil', ['info','-plist'], options);
  return JSON.parse(execFileSync('/usr/bin/plutil', ['-convert','json','-o','-','-'], {...options,input})).images;
}

const sameNode = (a, b) => a && b && a.dev === b.dev && a.ino === b.ino;

// A busy detach can leave the filesystem mounted, only the device attached,
// or neither. Return a target only when every original identity still agrees.
// null means confirmed gone, undefined means unsafe to retry.
function retryTarget(mount, previous, saved, stat, list) {
  if (!saved) return;
  const { disk, slice, image } = saved;
  try {
    const images = list();
    const records = images.filter(row => row['image-path'] === image ||
      row['system-entities'].some(e => e['dev-entry'] === disk || e['dev-entry'] === slice));
    const current = stat(mount, {throwIfNoEntry:false});
    const file = stat(image);
    if (!current?.isDirectory() || !file.isFile() || !sameNode(file, saved.file)) return;
    const uncovered = sameNode(current, saved.directory);
    const device = stat(disk, {throwIfNoEntry:false});
    const partition = stat(slice, {throwIfNoEntry:false});
    if (uncovered && !records.length && !device && !partition) return null;
    if (records.length !== 1 || records[0]['image-path'] !== image ||
        !device?.isBlockDevice() || !sameNode(device, saved.device) || device.rdev !== saved.device.rdev ||
        !partition?.isBlockDevice() || !sameNode(partition, saved.partition) || partition.rdev !== saved.partition.rdev) return;
    const entities = records[0]['system-entities'];
    if (entities.filter(e => e['dev-entry'] === disk).length !== 1 ||
        entities.filter(e => e['dev-entry'] === slice).length !== 1) return;
    const mounted = entities.filter(e => Object.hasOwn(e, 'mount-point'));
    if (uncovered && !mounted.length) return disk;
    if (previous === mount && sameNode(current, saved.mounted) && mounted.length === 1 &&
        mounted[0]['mount-point'] === mount && mounted[0]['dev-entry'] === slice) return mount;
  } catch {
    // Missing or invalid system information is not proof of detachment.
  }
}

// Do not retry an ambiguous error or act on a replacement volume. Only the
// final hdiutil diagnostic is considered, never private command output.
function detachDmg(mount, role, execute, stat, mounted, saved, list) {
  const label = 'detach-' + role;
  const current = stat(mount, {throwIfNoEntry:false});
  if (!current?.isDirectory() || !sameNode(current, mounted)) throw Error(label + ' stopped because the mount changed');
  let target = mount;
  for (let attempt = 1; ; attempt++) {
    try {
      execute(label, '/usr/bin/hdiutil', ['detach', target]);
      return;
    } catch (error) {
      const line = String(error.stderr ?? '').trim().split('\n').at(-1);
      const busy = [1, 16].includes(error.status)
        && /^hdiutil: (?:detach failed|couldn't (?:eject|unmount) "(?:\/dev\/)?disk\d+(?:s\d+)*") - (?:Resource busy|资源忙)$/.test(line);
      if (busy) {
        if (attempt < 3) {
          console.warn(`${label}: volume busy, rechecking in ${attempt}s (attempt ${attempt + 1}/3).`);
          Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, attempt * 1000);
        }
        target = retryTarget(mount, target, saved, stat, list);
        if (target === null) return;
        if (!target) throw Error(label + ' stopped because the mount changed or disk identity is uncertain');
        if (attempt < 3) continue;
      }
      const status = Number.isInteger(error.status) ? error.status : 'unknown';
      throw Error(`${label} failed (status ${status}, attempt ${attempt}${busy ? ', resource busy' : ''})`, {cause:error});
    }
  }
}

export function withMountedDmg(image, mount, mode, execute, inspect, stat = lstatSync, list = attachedImages) {
  if (mode !== 'readonly' && mode !== 'readwrite') throw Error('Invalid DMG mount mode');
  const role = mode === 'readonly' ? 'final-dmg' : 'layout-image';
  const parent = stat(dirname(mount)), directory = stat(mount);
  const output = execute('mount-' + role, '/usr/bin/hdiutil', [
    'attach', '-' + mode, '-nobrowse', '-noautoopen', '-mountpoint', mount, image,
  ]);
  const mounted = stat(mount);
  if (!mounted.isDirectory() || mounted.dev === parent.dev) throw Error('Missing DMG mount');
  const { dev, ino } = mounted;
  const saved = directory.dev === parent.dev && directory.isDirectory()
    ? rememberAttachment(output, image, mount, directory, mounted, stat) : undefined;
  let original;
  try {
    return inspect();
  } catch (error) {
    original = error;
    throw error;
  } finally {
    try {
      detachDmg(mount, role, execute, stat, { dev, ino }, saved, list);
    } catch (cleanup) {
      if (!original) throw cleanup;
      throw new AggregateError([original, cleanup], `${original.message} (also ${cleanup.message})`, {cause:original});
    }
  }
}

export function createDmg(volume, dmg, kind, execute) {
  const dir = dirname(dmg);
  const writable = createLayoutImage(volume, dir, kind, execute);
  const mount = mkdtempSync(join(dir, 'layout-volume-'));
  const hashes = withMountedDmg(writable, mount, 'readwrite', execute, () => {
    runLayout(execute, mount, false);
    // The writable mount can acquire a local event log. Never ship it.
    rmSync(join(mount, '.fseventsd'), { recursive: true, force: true });
    return volumeInventory(mount, kind, true);
  });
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
