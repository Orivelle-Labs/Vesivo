import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createDmg, stageDmgVolume, verifyDmgVolume, withMountedDmg } from '../../../tools/phase4/dmg.mjs';
import { ROOT, developerEnv, hash } from '../../../tools/phase4/integrity.mjs';
import { assertReleaseCommand } from '../../../tools/phase4/release.mjs';

function fixture() {
  const base = join(ROOT, '.local/phase4-test');
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(base, 'dmg layout-'));
  const app = join(dir, 'fixture.app'), volume = join(dir, 'volume');
  mkdirSync(app);
  writeFileSync(join(app, 'fixture.txt'), 'Test only');
  stageDmgVolume(volume, app);
  assert.deepEqual(readdirSync(volume).sort(), ['Applications', 'Vesivo.app']);
  return { dir, volume };
}

test('DMG rejects unlisted files, layout substitutions and a redirected Applications link', t => {
  const { dir, volume } = fixture();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = name => join(volume, name);
  mkdirSync(path('.background'));
  writeFileSync(path('.DS_Store'), 'layout');
  writeFileSync(path('.background/background.png'), 'picture');
  const files = ['.DS_Store', '.background/background.png'];
  const hashes = Object.fromEntries(files.map(name => [name, hash(readFileSync(path(name)))]));
  const check = expected => verifyDmgVolume(volume, 'self-signed', expected, () => assert.fail('Unexpected native check'));
  for (const file of files) {
    assert.throws(() => check({ ...hashes, [file]: '0'.repeat(64) }), /differs/);
  }
  for (const file of ['.extra', '.background/extra', '安装 Vesivo.txt', '签名信息.txt', '使用与恢复.md']) {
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
  symlinkSync(path('.background/background.png'), path('.DS_Store'));
  assert.throws(() => check(hashes), /Invalid DMG file/);
});

function busyError() {
  return Object.assign(new Error('hdiutil failed'), {
    status: 1, stderr: Buffer.from('hdiutil: create failed - Resource busy\n'),
  });
}

test('a busy DMG create retries with a fresh image and mounts only the successful attempt', t => {
  const { dir, volume } = fixture();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const images = [], mounted = new Error('mount reached');
  const execute = (label, bin, args) => {
    assert.equal(bin, '/usr/bin/hdiutil');
    if (label === 'create-layout-image') {
      assert.deepEqual(args.slice(0, -1), ['create', '-srcfolder', volume, '-volname', 'Vesivo', '-format', 'UDRW', '-fs', 'HFS+']);
      images.push(args.at(-1));
      writeFileSync(args.at(-1), 'image', { flag: 'wx' });
      if (images.length === 1) throw busyError();
      return;
    }
    assert.equal(label, 'mount-layout-image');
    assert.equal(args.at(-1), images[1]);
    throw mounted;
  };
  assert.throws(() => createDmg(volume, join(dir, 'Vesivo.dmg'), 'self-signed', execute), e => e === mounted);
  assert.equal(images.length, 2);
  assert.notEqual(images[0], images[1]);
});

test('release packaging stops after three busy creates and retains the last failure', t => {
  const { dir, volume } = fixture();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const images = new Set();
  const execute = (label, bin, args) => {
    assert.equal(label, 'create-layout-image');
    images.add(args.at(-1));
    assertReleaseCommand(bin, { status: 1, stderr: busyError().stderr.toString() }, 'create failed ' + images.size);
  };
  assert.throws(() => createDmg(volume, join(dir, 'Vesivo.dmg'), 'self-signed', execute), /create failed 3/);
  assert.equal(images.size, 3);
  assert.throws(() => assertReleaseCommand('/usr/bin/codesign', { status: 1, stderr: 'private' }, 'signing failed'),
    e => e.message === 'signing failed' && !('stderr' in e));
});

test('DMG creation stops on a permanent failure or a busy mount', t => {
  const { dir, volume } = fixture();
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [failure, stderr] of [['create-layout-image', 'hdiutil: create failed - Permission denied'],
    ['mount-layout-image', 'hdiutil: attach failed - Resource busy']]) {
    const error = Object.assign(new Error('failed'), { status: 1, stderr });
    const steps = [];
    const execute = label => {
      steps.push(label);
      if (label === failure) throw error;
    };
    assert.throws(() => createDmg(volume, join(dir, 'Vesivo.dmg'), 'developer-id', execute), e => e === error);
    assert.deepEqual(steps, failure === 'create-layout-image' ? [failure] : ['create-layout-image', failure]);
  }
});

// Simulate only the mount identity and hdiutil results. The Darwin tests
// below use real images for both writable and read-only mounts.
function fakeAttachment() {
  const mount = '/fixture/layout volume', image = '/fixture/layout image.dmg';
  const disk = '/dev/disk7', slice = disk + 's2';
  const dir = (dev, ino) => ({dev, ino, isDirectory: () => true});
  const volume = dir(42, 2), original = dir(1, 22);
  const device = (ino, rdev) => ({dev:3, ino, rdev, isBlockDevice: () => true});
  const files = new Map([
    ['/fixture', dir(1, 1)], [mount, original], [image, {dev:1, ino:33, isFile: () => true}],
    [disk, device(70, 40)], [slice, device(72, 42)],
  ]);
  const entities = [{'dev-entry':disk}, {'dev-entry':slice}];
  const record = {'image-path':image, 'system-entities':entities};
  const attach = () => {
    files.set(mount, volume);
    entities[1]['mount-point'] = mount;
    return disk+'   \tGUID_partition_scheme\t\n'+slice+'  \tApple_HFS   \t'+mount+'\n';
  };
  const unmount = () => {
    files.set(mount, original);
    delete entities[1]['mount-point'];
  };
  const eject = () => {
    unmount();
    files.delete(slice);
    files.delete(disk);
  };
  const list = () => files.has(disk) ? [record] : [];
  const stat = path => files.get(path);
  return {mount,image,disk,slice,dir,device,volume,files,record,entities,attach,unmount,eject,list,stat};
}

function simulatedMount(mode, detach, inspect = () => 'checked') {
  const fixture = fakeAttachment();
  const {mount, image, volume, stat, list} = fixture;
  const role = mode === 'readonly' ? 'final-dmg' : 'layout-image';
  const execute = (label,bin,args) => {
    assert.equal(bin, '/usr/bin/hdiutil');
    if (label === 'mount-' + role) {
      assert.deepEqual(args,['attach','-'+mode,'-nobrowse','-noautoopen','-mountpoint', mount, image]);
      return fixture.attach();
    }
    assert.equal(label,'detach-' + role);
    assert.deepEqual(args,['detach',mount]);
    detach(volume, fixture);
  };
  return withMountedDmg(image,mount,mode,execute,inspect,stat,list);
}

test('busy detach retries only the original volume and preserves the checked result', t => {
  const delays=[];
  t.mock.method(Atomics,'wait',(_a,_i,_v,time)=>delays.push(time));
  let calls=0,checked=0;
  const result=simulatedMount('readwrite',()=>{
    calls++;
    if (calls===1) assertReleaseCommand('/usr/bin/hdiutil',{status:16,stderr:Buffer.from('warning\nhdiutil: couldn\'t unmount "disk4" - 资源忙\n')},'detach');
    if (calls===2) assertReleaseCommand('/usr/bin/hdiutil',{status:1,stderr:'hdiutil: detach failed - Resource busy'},'detach');
  },()=>{checked++;return 'verified';});
  assert.equal(result,'verified');
  assert.deepEqual([calls,checked],[3,1]);
  assert.deepEqual(delays,[1000,2000]);
});

test('a persistent busy detach fails closed and does not print private diagnostics', t => {
  t.mock.method(Atomics,'wait',()=>{});
  let calls=0;
  assert.throws(()=>simulatedMount('readonly',()=>{
    calls++;
    assertReleaseCommand('/usr/bin/hdiutil',{status:16,stderr:'private\nhdiutil: couldn\'t eject "disk5s1" - Resource busy\n'},'detach');
  }), error=>/detach-final-dmg/.test(error.message) && /16/.test(error.message) && /busy/i.test(error.message)
      && !/private|disk5/.test(error.message));
  assert.equal(calls,3);
});

test('a changed mount, a wrong exit code and a permanent detach error never retry', t => {
  t.mock.method(Atomics,'wait',()=>{});
  for(const [status,stderr,changed] of [
    [16,'hdiutil: detach failed - Resource busy',true],
    [1,'hdiutil: detach failed - Permission denied',false],
    [1,'hdiutil: create failed - Resource busy',false],
    [17,'hdiutil: detach failed - Resource busy',false],
    [null,'',false],
  ]) {
    let calls=0;
    assert.throws(()=>simulatedMount('readwrite',disk=>{
      calls++;
      if(changed)disk.dev++;
      assertReleaseCommand('/usr/bin/hdiutil',{status,stderr},'detach');
    }), changed ? /mount changed/i : /detach-layout-image/);
    assert.equal(calls,1);
  }
});

test('a layout failure survives a simultaneous detach failure', t => {
  const original=new Error('Invalid layout');
  let calls=0;
  assert.throws(()=>simulatedMount('readonly',()=>{
    calls++;
    assertReleaseCommand('/usr/bin/hdiutil',{status:1,stderr:'private'},'detach');
  },()=>{throw original;}), error=>error.cause===original && /Invalid layout/.test(error.message)
    && /detach-final-dmg/.test(error.message) && !error.message.includes('private'));
  assert.equal(calls,1);
});

function busyAfterUnmount({ state = 'attached', output = 'buffer', changed = '', inspect = () => 'checked' } = {}) {
  const {mount,image,disk,slice,dir,device,files,record,entities,attach,unmount,eject,stat} = fakeAttachment();
  let calls = 0;
  const execute = (label, bin, args) => {
    assert.equal(bin, '/usr/bin/hdiutil');
    if (label === 'mount-layout-image') {
      const text = attach();
      if (changed === 'missing-attach') return;
      return output === 'buffer' ? Buffer.from(text) : output === 'string' ? text : {stdout:text};
    }
    assert.equal(label, 'detach-layout-image');
    if (++calls === 1) {
      assert.deepEqual(args, ['detach', mount]);
      if (changed !== 'reused-number') unmount();
      if (state === 'gone') eject();
      if (changed === 'directory') files.set(mount, dir(1, 99));
      if (changed === 'volume') files.set(mount, dir(43, 2));
      if (changed === 'image') files.set(image, {...files.get(image), ino:44});
      if (changed === 'device') files.set(slice, device(73, 42));
      if (changed === 'different-image' || changed === 'reused-number') record['image-path'] = '/fixture/another.dmg';
      if (changed === 'remounted') entities[1]['mount-point'] = '/another';
      if (changed === 'partition') entities[1]['dev-entry'] = disk+'s3';
      if (changed === 'duplicate') entities.push({...entities[1]});
      if (changed === 'invalid-mount') entities[1]['mount-point'] = false;
      // Never use a disk name printed in an error as the target of a retry.
      assertReleaseCommand(bin, {status:16,stderr:'hdiutil: couldn\'t eject "disk99" - Resource busy'}, 'busy');
    }
    assert.deepEqual(args, ['detach', disk]);
    assert.equal(changed, '');
    assert.equal(state, 'attached');
  };
  const list = () => {
    if (changed === 'unavailable') throw Error('/private/another.dmg');
    if (changed === 'ambiguous') return [record, record];
    if (changed === 'malformed') return [{}];
    return state === 'gone' || changed === 'missing-record' ? [] : [record];
  };
  const result = withMountedDmg(image, mount, 'readwrite', execute, inspect, stat, list);
  return {result, calls};
}

test('a busy eject after unmount finishes on the same image only, or confirms it already left', t => {
  t.mock.method(Atomics, 'wait', () => {});
  for (const output of ['buffer', 'string', 'result']) {
    let inspected = 0;
    const result = busyAfterUnmount({output, inspect: () => ++inspected});
    assert.deepEqual(result, {result:1, calls:2});
    assert.equal(inspected, 1);
  }
  assert.deepEqual(busyAfterUnmount({state:'gone'}), {result:'checked', calls:1});
});

test('a busy eject rejects a replacement, an ambiguous inventory or a volume mounted elsewhere', t => {
  t.mock.method(Atomics, 'wait', () => {});
  for (const changed of ['directory','volume','image','device','different-image','remounted','partition',
    'missing-record','ambiguous','malformed','unavailable','reused-number','missing-attach','duplicate','invalid-mount']) {
    assert.throws(() => busyAfterUnmount({changed}), error =>
      /mount changed|identity/.test(error.message) && !/disk7|another\.dmg|private/.test(error.message), changed);
  }
});

test('a busy last attempt can confirm a completed eject but never issues a fourth command', t => {
  t.mock.method(Atomics, 'wait', () => {});
  let calls = 0;
  const result = simulatedMount('readonly', (_volume, fixture) => {
    if (++calls === 3) fixture.eject();
    assertReleaseCommand('/usr/bin/hdiutil',{status:16,stderr:'hdiutil: detach failed - Resource busy'},'busy');
  });
  assert.equal(calls, 3);
  assert.equal(result, 'checked');
});

// Parse Finder's actual binary records independently of the Swift generator.
function checkLayout(mount) {
  assert.deepEqual(readdirSync(mount).sort(), ['.DS_Store', '.background', 'Applications', 'Vesivo.app']);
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
  assert.match(value('bwsp', 'WindowBounds'), /\{640, 374\}\}$/);
  assert.equal(value('bwsp', 'ShowToolbar'), 'false');
  assert.equal(value('icvp', 'arrangeBy'), 'none');
  assert.equal(Number(value('icvp', 'iconSize')), 104);
  assert.equal(Number(value('icvp', 'textSize')), 13);
  assert.equal(value('icvp', 'backgroundType'), '2');
  assert.ok(blob('.', 'icvp').includes('/.background/background.png'));
  const positions = { 'Vesivo.app': [175, 111], Applications: [465, 111] };
  assert.equal(bytes.toString('latin1').split('Ilocblob').length - 1, 3, 'two items plus hidden artwork');
  for (const [name, point] of Object.entries(positions)) {
    const icon = blob(name, 'Iloc');
    assert.deepEqual([icon.readUInt32BE(0), icon.readUInt32BE(4)], point, name);
  }
  const png = readFileSync(join(mount, '.background/background.png'));
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1280, 684]);
}

for (const kind of ['self-signed', 'developer-id']) {
  test(kind + ' layout survives UDZO conversion and read-only remount with a synthetic app',
    { skip: process.platform !== 'darwin' }, () => {
      const { dir, volume } = fixture();
      const env = { ...developerEnv(), TMPDIR: dir, CLANG_MODULE_CACHE_PATH: join(ROOT, '.local/clang-module-cache') };
      const execute = (_, cmd, args) => execFileSync(cmd, args, { env, stdio: 'pipe' });
      const image = join(dir, 'Vesivo.dmg'), mount = join(dir, 'readonly');
      const hashes = createDmg(volume, image, kind, execute);
      mkdirSync(mount);
      withMountedDmg(image, mount, 'readonly', execute, () => {
        verifyDmgVolume(mount, kind, hashes, execute);
        checkLayout(mount);
        assert.equal(readlinkSync(join(mount, 'Applications')), '/Applications');
        assert.equal(readFileSync(join(mount, 'Vesivo.app/fixture.txt'), 'utf8'), 'Test only');
        assert.deepEqual(Object.keys(hashes).sort(), ['.DS_Store', '.background/background.png']);
        assert.equal(hashes['.background/background.png'], hash(readFileSync(join(mount, '.background/background.png'))));
      });
      rmSync(dir, { recursive: true, force: true });
    });
}
