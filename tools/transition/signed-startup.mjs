// Run only after all four signed archives have passed the native installer checks.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { setTimeout as sleep } from 'node:timers/promises';
import { releaseVersion, validatePredecessor } from '../github/release.mjs';

const ci = process.env;
assert(process.platform === 'darwin' && process.arch === 'arm64' && ci.GITHUB_ACTIONS === 'true' &&
  ci.VESIVO_RUNNER_ENVIRONMENT === 'github-hosted' && ci.GITHUB_REPOSITORY === 'Orivelle-Labs/Vesivo' &&
  realpathSync(ci.GITHUB_WORKSPACE) === process.cwd(), 'Requires the hosted Vesivo macOS release runner');
const archives = process.argv.slice(2);
assert(archives.length === 4 && archives.every(file => isAbsolute(file) && file.endsWith('.app.tar.gz')));
const prior = validatePredecessor(ci.VESIVO_RELEASE_TAG, JSON.parse(ci.VESIVO_PREDECESSOR));
assert.equal(prior.tag, ci.VESIVO_PREVIOUS_TAG);
const target = releaseVersion(ci.VESIVO_RELEASE_TAG);
const stable = releaseVersion(prior.tag);
const local = join(process.cwd(), '.local');
assert.equal(realpathSync(local), local);
// The upgrade and clean-install scenarios must not share a profile.
for (const from of ['1.1.0', stable, 'fresh']) {
  const home = mkdtempSync(join(local, 'gui-' + from + '-'));
  const apps = join(home, 'Applications'), app = join(apps, 'Vesivo.app');
  const binary = join(app, 'Contents/MacOS/vesivo'), data = join(home, 'Library/Application Support/Vesivo');
  const lock = join(data, 'client.owner'), updates = join(data, 'updates');
  const env = { PATH: '/usr/bin:/bin:/usr/sbin:/sbin', LANG: 'en_US.UTF-8', HOME: home,
    CFFIXED_USER_HOME: home, TMPDIR: join(home, 'tmp') + '/', VESIVO_DATA_DIR: data };
  for (const dir of [apps, env.TMPDIR]) mkdirSync(dir, { mode: 0o700 });
  const exec = (file, ...args) => execFileSync(file, args, { cwd: home, env, encoding: 'utf8', timeout: 20000 }).trim();
  const processes = () => exec('/bin/ps', '-axww', '-o', 'pid=,ppid=,comm=').split('\n').map(line => line.trim().split(/\s+/u));
  const running = (pid, ppid, path) => processes().some(([id, parent, ...cmd]) =>
    +id === pid && +parent === ppid && cmd.join(' ') === path);
  async function until(check, message) {
    const deadline = Date.now() + 30000;
    do {
      if (check()) return;
      await sleep(350);
    } while (Date.now() < deadline);
    throw Error(message);
  }

  // Address our own child by PID and executable, never by app name or bundle ID.
  function application(pid, quit = false) {
    if (!running(pid, process.pid, binary)) return false;
    return exec('/usr/bin/osascript', '-l', 'JavaScript', '-e', `
      ObjC.import('AppKit');
      ObjC.import('CoreGraphics');
      const a = $.NSRunningApplication.runningApplicationWithProcessIdentifier(${pid});
      String(!a.isNil() && ObjC.unwrap(a.bundleIdentifier) === 'app.vesivo.client' &&
        (${quit} ? a.terminate : a.isFinishedLaunching &&
          ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0))).some(w =>
            w.kCGWindowOwnerPID === ${pid} && w.kCGWindowLayer === 0 &&
            w.kCGWindowBounds.Width >= 640 && w.kCGWindowBounds.Height >= 400)))`) === 'true';
  }

  function database(name, version) {
    const db = new DatabaseSync(join(data, name + '.sqlite'), { readOnly: true });
    try {
      assert.equal(db.prepare('PRAGMA quick_check').get().quick_check, 'ok');
      assert.equal(db.prepare('PRAGMA user_version').get().user_version, version);
      if (name === 'client') return db.prepare("SELECT value FROM settings WHERE key='takeover.v1'").get()?.value;
    } finally { db.close(); }
  }

  async function launch(target, from) {
    const legacy = target === '1.0.0';
    const worker = join(app, legacy ? 'Contents/Resources/resources/runtime/node' : 'Contents/Helpers/vesivo-worker');
    const child = spawn(binary, [], { cwd: home, env, stdio: ['ignore', 'inherit', 'inherit'] });
    await once(child, 'spawn');
    const live = () => child.exitCode === null && child.signalCode === null;
    let workerPid;
    try {
      await until(() => {
        assert(live(), 'Vesivo exited before startup');
        if (!existsSync(lock) || !existsSync(join(data, 'client.sqlite'))) return false;
        // The legacy worker creates the lock before writing its owner.
        const owner = readFileSync(lock, 'utf8');
        if (!owner.endsWith('}')) return false;
        workerPid = JSON.parse(owner).pid;
        return running(workerPid, child.pid, worker) && application(child.pid);
      }, 'Missing application window or database-owning worker');
      await sleep(2000);
      assert(live() && running(workerPid, child.pid, worker) && application(child.pid));
    } finally {
      if (live() && running(child.pid, process.pid, binary)) {
        assert(application(child.pid, true), 'Quit request declined');
        await until(() => !live(), 'Vesivo did not quit');
      }
    }
    assert.equal(child.exitCode, 0);
    assert(!processes().some(([id]) => +id === workerPid), 'Worker survived the application');
    assert(!existsSync(lock), 'Client lock survived the worker');
    database('native', 6);
    const raw = database('client', 2);
    if (legacy) return assert.equal(raw, undefined);
    assert(!readdirSync(updates).some(name => /^takeover[.-]/u.test(name)), 'Unfinished takeover');
    const record = JSON.parse(raw);
    assert.match(record.migrationId, /^[0-9a-f-]{36}$/u);
    assert.deepEqual(record, { schemaVersion: 1, status: 'completed', from, target,
      lastCompletedVersion: target, migrationId: record.migrationId, manifestVersion: target === '1.1.0' ? 4 : 5,
      dataVersions: { native: 6, client: 2, messages: 1 } });
    return record;
  }

  function install(archive, version) {
    exec('/usr/bin/tar', '-xzf', archive, '-C', apps);
    assert.equal(realpathSync(binary), binary);
    assert.equal(exec('/usr/bin/plutil', '-extract', 'CFBundleShortVersionString', 'raw', '-o', '-',
      join(app, 'Contents/Info.plist')), version);
  }
  let previous;
  if (from === '1.1.0') {
    install(archives[0], '1.0.0');
    await launch('1.0.0');
    console.log('Signed 1.0.0 launched and quit cleanly');
    renameSync(app, join(home, 'original.app'));
    install(archives[1], '1.1.0');
    previous = await launch('1.1.0', 'legacy');
    assert.deepEqual(await launch('1.1.0', 'legacy'), previous, 'Restart changed the completed migration');
    console.log('Signed 1.1.0 launched and quit twice with the same completed legacy migration');
    renameSync(app, join(home, 'transition.app'));
  } else if (from === stable) {
    install(archives[2], from);
    previous = await launch(from, 'fresh');
    assert.deepEqual(await launch(from, 'fresh'), previous, 'Restart changed the completed v5 registration');
    renameSync(app, join(home, 'previous.app'));
  }
  install(archives[3], target);
  const first = await launch(target, from);
  if (previous) assert.notEqual(first.migrationId, previous.migrationId);
  assert.deepEqual(await launch(target, from), first, 'Restart changed the completed v5 migration');
  console.log('Signed', target, 'launched and quit twice with a stable registration from', from);
}
