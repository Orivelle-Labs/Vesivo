/** Evidence gate only; never logs in, calls a model, or changes external state. */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
export const REQUIRED={
 regression:['offline'],migration:['offline'],queue:['offline'],'model.fixture':['offline','local_service'],'model.real':['native','real_model'],'model.codex':['offline','native','real_model'],authorization:['offline'],recovery:['offline'],'tasks.memory.backend':['offline'],'tasks.memory.gui':['native'],
 'scenario.document.offline':['offline'],'scenario.document.real':['native','real_model','feishu'],'scenario.commitment.offline':['offline'],'scenario.commitment.real':['native','real_model','feishu'],'scenario.meeting.offline':['offline'],'scenario.meeting.real':['native','real_model','feishu'],
 'frontend.build':['static'],'native.build':['static'],bundle:['static'],'worker.bundle':['offline'],'native.startup_visual':['native'],'native.lifecycle':['native'],privacy:['static','offline'],review:['independent_review'],
};
const statuses=new Set(['passed','failed','not_run','in_progress']);
const evidencePath=p=>typeof p==='string'&&/^(?:docs|evidence)\/phase3\/[A-Za-z0-9_.\/-]+$/.test(p)&&!p.split('/').some(x=>x==='..'||x==='.'||x==='');
export function validateReport(report,{gate=false}={}){
 const errors=[];if(!report||report.schemaVersion!==1||report.phase!==3||!['in_progress','complete'].includes(report.status)||!Array.isArray(report.cases))return{ok:false,gatePassed:false,errors:['Invalid phase-three report']};
 const raw=JSON.stringify(report);if(/\b(?:oc_|ou_|om_|cli_)[A-Za-z0-9_-]{5,}|sk-[A-Za-z0-9_-]{16,}|"(?:apiKey|accessToken|refreshToken|rawStdout|rawStderr)"\s*:|\/Users\/|\.local\//i.test(raw))errors.push('Public evidence contains private identifiers, credentials or private paths');
 const seen=new Set();for(const c of report.cases){if(!c||!Object.hasOwn(REQUIRED,c.id)||seen.has(c.id)){errors.push('Unknown or duplicate required case');continue;}seen.add(c.id);if(!statuses.has(c.status)||!Array.isArray(c.sources)||!Array.isArray(c.evidence)||c.evidence.some(p=>!evidencePath(p))||typeof c.observed!=='string')errors.push('Invalid case record');if(c.status==='passed'&&(!c.checkedAt||!c.evidence.length||REQUIRED[c.id].some(s=>!c.sources.includes(s))))errors.push('Passing case lacks required direct evidence sources');}
 for(const id of Object.keys(REQUIRED))if(!seen.has(id))errors.push('Required case missing: '+id);
 const complete=Object.keys(REQUIRED).every(id=>report.cases.some(c=>c?.id===id&&c.status==='passed'))&&report.review?.independent===true&&report.review?.blockingOpen===0&&report.review?.complete===true&&report.realVenues?.includes('p2p')&&report.realVenues?.includes('group')&&report.actualCalls?.model>0&&report.actualCalls?.codex>0;
 if(report.status==='complete'&&!complete)errors.push('Core real scenarios, native lifecycle or independent review remain incomplete');
 if(gate&&!complete)errors.push('Phase three is not complete; fixture evidence cannot replace actual model/Feishu/native results');
 return{ok:errors.length===0,gatePassed:gate&&complete&&errors.length===0,errors};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{const gate=process.argv.includes('--gate');const report=JSON.parse(readFileSync(new URL('../../evidence/phase3/acceptance.json',import.meta.url)));const result=validateReport(report,{gate});console.log(JSON.stringify(result,null,2));process.exitCode=result.ok?0:1;}catch{console.log('{"ok":false,"gatePassed":false,"errors":["Phase-three report unreadable"]}');process.exitCode=1;}}
