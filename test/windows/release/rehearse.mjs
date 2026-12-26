// Offline only. Sign the exact local NSIS bytes with an ephemeral test key.
// The production release builder never imports this module.
import { spawnSync } from 'node:child_process';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { lstatSync, readFileSync } from 'node:fs';
import { basename, isAbsolute, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { releaseNames, repository, verifyUpdaterSignature } from '../../../tools/github/release.mjs';

const version = '1.3.0';
const tag = 'v' + version;
const windows = 'windows-x86_64';
const setup = 'Vesivo-' + tag + '-' + windows + '-setup.exe';
const archive = releaseNames(version).update;
const base = 'https://github.com/' + repository + '/releases/download/' + tag + '/';
const hash = data => createHash('sha256').update(data).digest('hex');
const encode = data => Buffer.from(data).toString('base64');

export function issue(installer) {
  const {publicKey, privateKey} = generateKeyPairSync('ed25519');
  const id = randomBytes(8);
  const ed = publicKey.export({format:'der', type:'spki'}).subarray(-32);
  const wireKey = encode('untrusted comment: isolated rehearsal\n' +
    encode(Buffer.concat([Buffer.from('Ed'), id, ed])) + '\n');
  function entry(name, bytes) {
    const comment = 'timestamp:1700000000\tfile:' + name + '\tversion:' + version;
    const payload = sign(null, createHash('blake2b512').update(bytes).digest(), privateKey);
    const packet = Buffer.concat([Buffer.from('ED'), id, payload]);
    const binding = sign(null, Buffer.concat([payload, Buffer.from(comment)]), privateKey);
    const signature = encode(['untrusted comment: isolated rehearsal', encode(packet),
      'trusted comment: ' + comment, encode(binding), ''].join('\n'));
    return {url:base + name, signature};
  }
  const mac = 'Synthetic macOS update archive for ' + tag + '\n';
  const platforms = {'darwin-aarch64':entry(archive, mac), [windows]:entry(setup, installer)};
  const manifest = JSON.stringify({version, platforms}, null, 2) + '\n';
  const asset = (name, bytes) => ({
    name, state:'uploaded', size:Buffer.byteLength(bytes), digest:'sha256:' + hash(bytes),
    browser_download_url:base + name,
  });
  const releases = [
    {tag_name:'v1.2.99', draft:false, prerelease:false},
    {tag_name:tag, draft:false, prerelease:false, assets:[
      asset('release.json', manifest), asset(archive, mac), asset(setup, installer),
    ]},
  ];
  return {publicKey:wireKey, manifest, releases, mac};
}

export function nsis(bytes) {
  if (bytes.length < 64 || bytes.toString('latin1', 0, 2) !== 'MZ') return false;
  const pe = bytes.readUInt32LE(60);
  // The bootstrap executable itself may be 32-bit even for an x86_64 app.
  return pe >= 64 && bytes.toString('latin1', pe, pe + 4) === 'PE\0\0' &&
    bytes.includes(Buffer.from('\xef\xbe\xad\xdeNullsoftInst', 'latin1'), pe + 4);
}

async function rehearse() {
  const env = process.env;
  if (process.platform !== 'win32' || process.arch !== 'x64' ||
      env.GITHUB_ACTIONS !== 'true' || env.GITHUB_REPOSITORY !== repository ||
      env.RUNNER_ENVIRONMENT !== 'github-hosted' || env.RUNNER_ARCH !== 'X64' ||
      env.RUNNER_OS !== 'Windows') {
    throw Error('Requires a disposable hosted Windows x64 runner.');
  }
  const [first, file, second, target, ...rest] = process.argv.slice(2);
  if (first !== '--installer' || !file || !isAbsolute(file) || basename(file) !== setup ||
      second !== '--version' || target !== version || rest.length) {
    throw Error('Expected the absolute path of the 1.3.0 rehearsal installer.');
  }
  const config = JSON.parse(readFileSync('config/release.json', 'utf8'));
  if (config.version !== version || config.updateMode !== 'manual' ||
      config.distribution !== 'engineering-only' || config.architecture !== 'x86_64' ||
      config.resourceProtocolVersion !== 5 || Object.hasOwn(config, 'updaterPublicKey')) {
    throw Error('Expected a staged build with no online update channel.');
  }
  const stat = lstatSync(file);
  if (!stat.isFile() || stat.nlink !== 1 || !stat.size || stat.size > 512 * 1024 * 1024) {
    throw Error('Expected one nonempty bounded installer file.');
  }
  const bytes = readFileSync(file);
  if (bytes.length !== stat.size || !nsis(bytes)) throw Error('Expected a Windows NSIS installer.');
  const fixture = issue(bytes);
  const entry = JSON.parse(fixture.manifest).platforms[windows];
  await verifyUpdaterSignature(file, entry.signature, version, fixture.publicKey);

  // Run inside stageBuild's source directory, never in the original checkout.
  // The test receives only public data and the local path. It does not install.
  const test = 'updates::manifest::tests::signed_nsis_rehearsal';
  const result = spawnSync('cargo', [
    'test', '--locked', '--release', '-p', 'vesivo', '--lib', '--features', 'tauri/custom-protocol',
    test, '--', '--ignored', '--exact', '--format', 'pretty', '--color', 'never',
  ], {
    env:{...env, VESIVO_TEST_UPDATE_WIRE:JSON.stringify(fixture), VESIVO_TEST_INSTALLER:file},
    encoding:'utf8', stdio:['ignore', 'pipe', 'inherit'],
  });
  if (result.status !== 0 || !result.stdout.includes('test ' + test + ' ... ok') ||
      !result.stdout.includes('test result: ok. 1 passed; 0 failed')) {
    throw Error('Native shared-manifest rehearsal failed or did not run.');
  }
  return {ok:true, version, channel:'release.json', platforms:['darwin-aarch64', windows],
    installer:setup, bytes:stat.size, sha256:hash(bytes), signature:'ephemeral-test',
    nativeVerified:true, onlineUpdates:false, installed:false, published:false};
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  console.log(JSON.stringify(await rehearse()));
}
