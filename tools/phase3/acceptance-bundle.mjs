import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { fileURLToPath,pathToFileURL } from 'node:url';
import { inspectBundle,inspectResources } from '../phase2/acceptance-bundle.mjs';
export { inspectResources };
const root=fileURLToPath(new URL('../../',import.meta.url));
export function phase3Options(){const read=p=>JSON.parse(readFileSync(resolve(root,p)));return {phase:3,nodeDigest:read('config/runtime-lock.json').binary.sha256,cliDigest:read('config/cli-lock.json').binary.sha256,reviewedSources:read('config/phase3-assets.json').reviewedSources,expectedManifestDigest:createHash('sha256').update(readFileSync(resolve(root,'src-tauri/resources/manifest.json'))).digest('hex')};}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{if(!process.argv[2]?.endsWith('.app'))throw Error('App path required');const result=inspectBundle(resolve(process.argv[2]),phase3Options());process.stdout.write(JSON.stringify(result,null,2)+'\n');process.exitCode=result.ok?0:1;}catch{process.stdout.write('{"ok":false,"evidenceType":"static","launched":false,"errors":["Phase-three bundle inspection prerequisites missing"]}\n');process.exitCode=1;}}
