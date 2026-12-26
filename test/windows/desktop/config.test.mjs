import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { windowsIcon } from '../../../src-tauri/icons/windows.mjs';

const root = new URL('../../../src-tauri/', import.meta.url);
const read = file => readFileSync(new URL(file, root));
const json = file => JSON.parse(read(file));

test('Windows CLI pins cover the same upstream tag and revision across checkout line endings', () => {
  const lock = read('../config/cli-lock.json').toString('utf8').replaceAll('\r\n', '\n');
  const cli = JSON.parse(lock);
  const pins = json('../config/windows-assets.json');
  assert.equal(createHash('sha256').update(lock).digest('hex'), pins.cliLockSha256);
  assert.equal(cli.tag, 'v' + cli.version);
  assert.equal(cli.sourceRepository, 'https://github.com/larksuite/cli');
  assert.match(cli.sourceRevision, /^[0-9a-f]{40}$/);
  for (const digest of [pins.archiveSha256, pins.binarySha256, pins.licenseSha256]) {
    assert.match(digest, /^[0-9a-f]{64}$/);
  }
  assert.notEqual(pins.archiveSha256, cli.artifact.sha256);
  assert.notEqual(pins.binarySha256, cli.binary.sha256);
});

test('the Windows overlay keeps the main window visible and replaces the macOS layout', () => {
  const mac = json('tauri.conf.json');
  const win = json('tauri.windows.conf.json');
  const [main] = win.app.windows;
  assert.equal(win.app.windows.length, 1);
  assert.equal(main.label, 'main');
  assert.equal(main.visible, true);
  assert.equal(main.decorations, true);
  assert.equal(main.incognito, true);
  assert.equal(main.useHttpsScheme, false);
  assert.equal(main.trafficLightPosition, undefined);
  assert.equal(mac.app.windows[0].titleBarStyle, 'Overlay');
  assert.equal(win.app.security, undefined, 'inherit the shared CSP');
  assert.ok(mac.app.security.csp.includes('http://ipc.localhost'));

  // Tauri merges platform configuration as a JSON Merge Patch.
  const resources = { ...mac.bundle.resources };
  for (const [key, value] of Object.entries(win.bundle.resources)) {
    if (value === null) delete resources[key];
    else resources[key] = value;
  }
  const files = [
    'manifest.json', 'cli/lark-cli.exe', 'worker/vesivo-worker.exe',
    'licenses/lark-cli-LICENSE', 'licenses/lucide-LICENSE',
  ].map(file => 'resources/' + file);
  assert.deepEqual(resources, Object.fromEntries(files.map(file => [file, file])));
});

test('Windows embeds exactly the approved RGBA artwork in a deterministic ICO', () => {
  const png = read('icons/icon.png');
  const ico = read(json('tauri.windows.conf.json').bundle.icon[0]);
  assert.deepEqual(ico, windowsIcon(png));
  assert.equal(ico.subarray(0, 14).toString('hex'), '0000010001000000000001002000');
  assert.equal(ico.readUInt32LE(14), png.length);
  assert.deepEqual(ico.subarray(ico.readUInt32LE(18)), png);
});
