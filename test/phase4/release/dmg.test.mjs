import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createDmg, stageDmgVolume, verifyDmgVolume } from '../../../tools/phase4/dmg.mjs';
import { ROOT, developerEnv, hash } from '../../../tools/phase4/integrity.mjs';

function fixture(kind) {
  const base = join(ROOT, '.local/phase4-test');
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(base, 'dmg layout-'));
  const app = join(dir, 'fixture.app'), volume = join(dir, 'volume');
  mkdirSync(app);
  writeFileSync(join(app, 'fixture.txt'), 'Test only');
  stageDmgVolume(volume, app, kind, 'Fixture certificate');
  return { dir, volume };
}

test('DMG rejects unlisted files, layout substitutions and a redirected Applications link', t => {
  const { dir, volume } = fixture('self-signed');
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = name => join(volume, name);
  mkdirSync(path('.background'));
  writeFileSync(path('.DS_Store'), 'layout');
  writeFileSync(path('.background/background.png'), 'picture');
  const files = ['安装 Vesivo.txt', '签名信息.txt', '使用与恢复.md', '.DS_Store', '.background/background.png'];
  const hashes = Object.fromEntries(files.map(name => [name, hash(readFileSync(path(name)))]));
  const check = expected => verifyDmgVolume(volume, 'self-signed', expected, () => assert.fail('Unexpected native check'));
  for (const file of files) {
    assert.throws(() => check({ ...hashes, [file]: '0'.repeat(64) }), /differs/);
  }
  for (const file of ['.extra', '.background/extra']) {
    writeFileSync(path(file), 'extra');
    assert.throws(() => check(hashes), /Unexpected DMG/);
    unlinkSync(path(file));
  }
  unlinkSync(path('Applications'));
  symlinkSync('/tmp', path('Applications'));
  assert.throws(() => check(hashes), /Invalid Applications/);
  unlinkSync(path('Applications'));
  symlinkSync('/Applications', path('Applications'));
  unlinkSync(path('.DS_Store'));
  symlinkSync(path('签名信息.txt'), path('.DS_Store'));
  assert.throws(() => check(hashes), /Invalid DMG file/);
});

// Parse Finder's actual binary records independently of the Swift generator.
function checkLayout(mount, selfSigned) {
  const bytes = readFileSync(join(mount, '.DS_Store'));
  assert.equal(bytes.toString('ascii', 4, 8), 'Bud1');
  assert.equal(bytes.includes('/Users/'), false);
  function blob(name, code) {
    const header = Buffer.concat([Buffer.from(name, 'utf16le').swap16(), Buffer.from(code + 'blob')]);
    const start = bytes.indexOf(header);
    assert.ok(start >= 0, name + ' ' + code);
    const size = start + header.length;
    return bytes.subarray(size + 4, size + 4 + bytes.readUInt32BE(size));
  }
  const value = (code, key) => execFileSync('/usr/bin/plutil', ['-extract', key, 'raw', '-o', '-', '-'],
    { input: blob('.', code), encoding: 'utf8' }).trim();
  assert.match(value('bwsp', 'WindowBounds'), /\{660, 572\}\}$/);
  assert.equal(value('bwsp', 'ShowToolbar'), 'false');
  assert.equal(value('icvp', 'arrangeBy'), 'none');
  assert.equal(Number(value('icvp', 'iconSize')), 92);
  assert.equal(value('icvp', 'backgroundType'), '2');
  assert.ok(blob('.', 'icvp').includes('/.background/background.png'));
  const positions = {
    'Vesivo.app': [182, 172], Applications: [478, 172],
    '安装 Vesivo.txt': [selfSigned ? 142 : 182, 392], '使用与恢复.md': [selfSigned ? 518 : 478, 392],
    ...(selfSigned ? { '签名信息.txt': [330, 392] } : {}),
  };
  for (const [name, point] of Object.entries(positions)) {
    const icon = blob(name, 'Iloc');
    assert.deepEqual([icon.readUInt32BE(0), icon.readUInt32BE(4)], point, name);
  }
  const png = readFileSync(join(mount, '.background/background.png'));
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1320, 1144]);
}

for (const kind of ['self-signed', 'developer-id']) {
  test(kind + ' layout survives UDZO conversion and read-only remount with a synthetic app',
    { skip: process.platform !== 'darwin' }, () => {
      const { dir, volume } = fixture(kind);
      const env = { ...developerEnv(), TMPDIR: dir, CLANG_MODULE_CACHE_PATH: join(ROOT, '.local/clang-module-cache') };
      const execute = (_, cmd, args) => execFileSync(cmd, args, { env, stdio: 'pipe' });
      const image = join(dir, 'Vesivo.dmg'), mount = join(dir, 'readonly');
      const hashes = createDmg(volume, image, kind, execute);
      mkdirSync(mount);
      execute('mount', '/usr/bin/hdiutil', ['attach', '-readonly', '-noautoopen', '-nobrowse', '-mountpoint', mount, image]);
      try {
        verifyDmgVolume(mount, kind, hashes, execute);
        checkLayout(mount, kind === 'self-signed');
        assert.equal(readlinkSync(join(mount, 'Applications')), '/Applications');
        assert.equal(readFileSync(join(mount, 'Vesivo.app/fixture.txt'), 'utf8'), 'Test only');
        assert.equal(readFileSync(join(mount, '安装 Vesivo.txt'), 'utf8').includes('未经过 Apple 公证'), kind === 'self-signed');
        assert.equal(hashes['使用与恢复.md'], hash(readFileSync(join(ROOT, 'docs/phase4/user/guide.md'))));
      } finally {
        execute('detach', '/usr/bin/hdiutil', ['detach', mount]);
      }
      rmSync(dir, { recursive: true, force: true });
    });
}
