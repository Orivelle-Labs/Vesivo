// Sign the private executable before compiling the host. The final bytes,
// including its signature, are bound by a digest in the signed host.
import {copyFileSync,mkdirSync,readFileSync,chmodSync} from 'node:fs';
import {join,dirname} from 'node:path';
import {hash} from './integrity.mjs';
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
export function installWorker(app,helper,env){
  const dest=join(app,workerPath);
  mkdirSync(dirname(dest),{recursive:true});
  copyFileSync(helper,dest);
  if(hash(readFileSync(dest))!==env.VESIVO_WORKER_SHA256||!readFileSync(join(app,'Contents/MacOS/vesivo')).includes(Buffer.from(env.VESIVO_WORKER_SHA256)))throw Error('Host and signed Rust worker differ');
}
