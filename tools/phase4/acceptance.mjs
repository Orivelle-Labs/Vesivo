/** Evidence bookkeeping is not a replacement for direct Apple/macOS/user receipts. */
import { existsSync, readFileSync, lstatSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { ROOT, safePath, readJSON, hash, releaseConfig } from './integrity.mjs';
const required = {
  engineering:['offline'], resources:['signed_native'], apple_signing:['real_apple_signing'], apple_notarization:['real_apple_notarization'], clean_install:['real_macos','real_distribution'], first_connection:['real_feishu','real_macos'], api_real:['real_model','signed_native'], codex_real:['real_model','signed_native'], upgrade:['offline','real_macos','real_keychain'], macos15:['real_macos15'], macos_newer:['real_macos_newer'], lifecycle:['real_macos'], sleep_wake:['real_sleep_wake'], documentation:['static'], independent_review:['independent_source','independent_artifact'], integration:['git']
};
const statuses=new Set(['passed','failed','not_run','skipped']);
export function checkAcceptance(value,{gate=false,root=ROOT}={}) {
  const errors=[],c=releaseConfig(root),ids=new Set();
  if(value?.schemaVersion!==1||value?.phase!==4||value?.version!==c.version||value?.buildNumber!==c.buildNumber||value?.architecture!=='arm64'||value?.minimumSystemVersion!=='15.0'||typeof value?.publiclyReleased!=='boolean')errors.push('Invalid phase-four evidence header');
  for(const item of value?.cases??[]) {
    if(!Object.hasOwn(required,item.id)||ids.has(item.id)||!statuses.has(item.status)||!Array.isArray(item.sources)||!Array.isArray(item.evidence)||typeof item.observed!=='string') {errors.push('Invalid or duplicate case');continue;}ids.add(item.id);
    for(const path of item.evidence)if(!safePath(path)||!existsSync(join(root,path))||!lstatSync(join(root,path)).isFile()||lstatSync(join(root,path)).isSymbolicLink())errors.push(`Missing owning evidence: ${item.id}`);
    if(item.status==='passed'&&(!required[item.id].every(s=>item.sources.includes(s))||!item.evidence.length))errors.push(`Passed case lacks necessary direct evidence class: ${item.id}`);
    if(gate&&item.status!=='passed')errors.push(`First-release requirement not passed: ${item.id}`);
  }
  if(ids.size!==Object.keys(required).length)errors.push('Missing required first-release case');
  if(gate) {
    if(!value.review?.independent||!value.review?.complete||value.review?.blockingOpen!==0)errors.push('Final independent review not complete');
    const artifact=value.artifact;
    if(!artifact||!safePath(artifact.receipt??'')||!existsSync(join(root,artifact.receipt??'')))errors.push('Final sealed Apple artifact receipt missing');
    else {
      try {
        const r=readJSON(join(root,artifact.receipt));
        if(r.status!=='apple_sealed_acceptance_pending'||r.version!==c.version||r.buildNumber!==c.buildNumber||r.notarization?.app?.status!=='Accepted'||!r.notarization?.app?.stapled||r.notarization?.dmg?.status!=='Accepted'||!r.notarization?.dmg?.stapled||r.dmg?.sha256!==artifact.dmgSha256||!safePath(artifact.dmg??'')||hash(readFileSync(join(root,artifact.dmg)))!==artifact.dmgSha256)errors.push('Final DMG bytes or real Apple receipt binding missing');
      }catch{errors.push('Final Apple artifact cannot be verified');}
    }
  }
  return{ok:errors.length===0,gate,phase:4,complete:gate&&errors.length===0,publiclyReleased:value?.publiclyReleased===true,errors};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{const result=checkAcceptance(readJSON(join(ROOT,'evidence/phase4/acceptance.json')),{gate:process.argv.includes('--gate')});console.log(JSON.stringify(result,null,2));process.exitCode=result.ok?0:1;}catch{console.error('Phase-four evidence unreadable');process.exitCode=1;}}
