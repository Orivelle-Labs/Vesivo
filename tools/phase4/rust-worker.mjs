// Sign the private executable before compiling the host. The final bytes,
// including its signature, are bound by a digest in the signed host.
import {copyFileSync,mkdirSync,readFileSync,chmodSync,writeFileSync,lstatSync} from 'node:fs';
import {join,dirname} from 'node:path';
import { assertRustResources, createManifest, hash, inspectResources, pinnedSelfSignedCertificate, readJSON, readPlist, verifySignature } from './integrity.mjs';
export const workerIdentifier='app.vesivo.client.worker';
export const workerPath='Contents/Helpers/vesivo-worker';
export function prepareWorker(stage,env,execute,sign,profile='release'){
  const args=['build','--manifest-path',join(stage,'Cargo.toml'),'-p','vesivo-worker','--locked','--offline'];
  if(profile==='release')args.push('--release');
  execute('cargo',args);
  const out=join(env.CARGO_TARGET_DIR,profile,'Helpers/vesivo-worker');
  mkdirSync(dirname(out),{recursive:true});
  copyFileSync(join(env.CARGO_TARGET_DIR,profile,'vesivo-worker'),out);
  chmodSync(out,0o755);
  if(sign)sign(out,workerIdentifier);
  else execute('/usr/bin/codesign',['--force','-s','-','--identifier',workerIdentifier,'--timestamp=none',out]);
  execute('/usr/bin/codesign',['--verify','--strict',out]);
  env.VESIVO_WORKER_SHA256=hash(readFileSync(out));
  return out;
}

// All staged builds embed a manifest for the final signed executable bytes.
// Development uses the upstream CLI. A substituted CLI must have Vesivo's
// pinned signature, including in offline engineering upgrade rehearsals.
export function sealWorkerManifest(stage, helper, sourceCommit) {
  const config = readJSON(join(stage, 'config/release.json'));
  assertRustResources(config);
  const resources = join(stage, 'src-tauri/resources');
  const stat = lstatSync(helper);
  if (!stat.isFile() || stat.nlink !== 1 || !(stat.mode & 0o111) || !stat.size)
    throw Error('Expected a regular signed Rust worker');
  const [cli] = config.nestedCode;
  const cliLock = readJSON(join(stage, 'config/cli-lock.json'));
  const signer = pinnedSelfSignedCertificate(stage);
  const manifest = createManifest(resources, {
    protocolVersion: 3, bundleIdentifier: config.bundleIdentifier,
    version: config.version, buildNumber: config.buildNumber, sourceCommit,
    signer, upstreamBinaries: { [cli.path]: cliLock.binary.sha256 },
    workerSha256: hash(readFileSync(helper)),
  }, stage);
  const engineering = config.distribution === 'engineering-only';
  const cliBinary = join(resources, cli.path);
  if (!engineering || hash(readFileSync(cliBinary)) !== cliLock.binary.sha256) {
    const proof = verifySignature(cliBinary, {
      ...signer, identifier: cli.identifier, entitlements: readPlist(join(stage, cli.entitlements)),
    });
    if (!proof.ok) throw Error(proof.errors.join('; '));
  }
  writeFileSync(join(resources, 'manifest.json'), manifest);
  const result = inspectResources(resources, { trustedManifest: manifest, root: stage });
  if (!result.ok) throw Error(result.errors.join('; '));
  return manifest;
}

export function installWorker(app,helper,env){
  const dest=join(app,workerPath);
  mkdirSync(dirname(dest),{recursive:true});
  copyFileSync(helper,dest);
  if(hash(readFileSync(dest))!==env.VESIVO_WORKER_SHA256||!readFileSync(join(app,'Contents/MacOS/vesivo')).includes(Buffer.from(env.VESIVO_WORKER_SHA256)))throw Error('Host and signed Rust worker differ');
}
