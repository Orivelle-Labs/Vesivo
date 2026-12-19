import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { resolveVersion } from './version.mjs';

const args=process.argv.slice(2);
if(['dev','build'].includes(args[0])){
  const {version,buildNumber}=resolveVersion();
  const separator=args.indexOf('--');
  args.splice(separator<0?args.length:separator,0,'--config',JSON.stringify({version,bundle:{macOS:{bundleVersion:buildNumber}}}));
}
const cli=fileURLToPath(new URL('../node_modules/@tauri-apps/cli/tauri.js',import.meta.url));
const result=spawnSync(process.execPath,[cli,...args],{stdio:'inherit'});
if(result.error)throw result.error;
process.exitCode=result.status??1;
