export class ClientError extends Error {constructor(kind,message){super(message);this.kind=kind;}}
export const fail=(kind,message)=>{throw new ClientError(kind,message);};
export const ACTIONS=['read_context','search_documents','reply','create_tasks'];
export const INTERNAL=new Set(['runtime.sleep','runtime.wake','runtime.shutdown','native.bump','native.modelChanged']);
const empty=[];
export const FIELDS={
 snapshot:empty,'connection.prepare':['acceptIndependentStorage'],'connection.start':['mode'],'connection.openBrowser':empty,'connection.complete':empty,'connection.confirmIdentity':empty,'connection.cancel':empty,'connection.disconnect':empty,
 'connection.archivePreparation':['attemptId','confirm'],
 'connection.authorizeTools':['capabilities','confirm'],
 'chats.discover':['chatType','pageToken','recent'],'chats.seen':['chatId','activityId'],'chats.update':['processing','readMode','chatId','selected','paused','marker','actions','decision','expiresAtMs'],
 'documents.resolveWiki':['sourceUrl','confirm'],
 'reading.inbox':['confirm','drafts','modelFingerprint','extendGrantId'],
 'reading.pause':['grantId','paused'],
 'reading.grant':['scope','chatIds','earliestReadSec','expiresAtMs','maxWindowsPerChat','maxMessagesPerWindow','maxRequestsPerWindow','minIntervalMs'],'reading.revoke':['grantId'],'reading.run':['grantId','chatId'],
 'runtime.pause':['paused'],'preferences.save':['appearance','defaultMarker'],'data.messages':['chatId','offset','limit'],'data.operations':['offset','limit'],'data.deleteBodies':empty,'data.clearConfiguration':['confirm'],'data.eraseAll':['confirm'],
 'runtime.sleep':empty,'runtime.wake':empty,'runtime.shutdown':empty,'native.bump':empty,
 'native.modelChanged':['model'],
 'agent.learnNow':['modelFingerprint'],
 'agent.learning':['enabled','hour','weekDay','monthDay','limit','modelFingerprint'],
 'memory.samples':['sampleIds','confirm'],'memory.manage':['memoryId','action'],
 'agent.configure':['enabled'],'agent.budget.save':['budget'],
 'agent.policy.save':['chatId','enabled','expiresAtMs','readGrantId','modelConsent','actions','documentIds','documentSources','disclosureDocumentIds','calendarId','attendeeIds','budget'],
 'agent.policy.default':['enabled','expiresAtMs','readGrantId','modelConsent','actions','documentIds','documentSources','disclosureDocumentIds','calendarId','attendeeIds','budget'],
 'agent.policy.inherit':['chatId'],
 'agent.policy.revoke':['policyId'],'agent.takeover':['chatId','takenOver'],
 'tasks.capture':['chatId','messageId','title'],
 'tasks.inbox':['taskId','version','action','note'],'tasks.work':['offset','limit'],
 'tasks.create':['chatId','title','instruction','dueAtMs','completionCriteria'],'tasks.update':['taskId','title','dueAtMs','completionCriteria'],
 'tasks.control':['taskId','action'],'tasks.get':['taskId'],'approvals.decide':['approvalId','decision','replyText','review'],'tasks.review':['taskId','confirm'],
 'tasks.list':['offset','limit'],'memory.list':['offset','limit'],
 'memory.save':['memoryId','chatId','text','kind','expiresAtMs','allowedChatIds'],'memory.delete':['memoryId'],
};
export const READ_ONLY=new Set(['snapshot','data.messages','data.operations','tasks.get','tasks.work','tasks.list','memory.list']);
export const object=x=>!!x&&typeof x==='object'&&!Array.isArray(x);
export const integer=(x,min=0,max=Number.MAX_SAFE_INTEGER)=>Number.isSafeInteger(x)&&x>=min&&x<=max;
export const stableId=x=>typeof x==='string'&&/^[A-Za-z0-9_.:-]{1,160}$/.test(x);
export function validateRequest(r,{internal=false}={}) {
 if(!object(r)||Object.keys(r).some(k=>!['requestId','method','params','expectedRevision'].includes(k))||!stableId(r.requestId)||typeof r.method!=='string'||!Object.hasOwn(FIELDS,r.method)||(!internal&&INTERNAL.has(r.method)))fail('validation','不支持的客户端操作。');
 if(!object(r.params)||Object.keys(r.params).some(k=>!FIELDS[r.method].includes(k)))fail('validation','操作包含不支持的字段。');
 if(r.method==='connection.archivePreparation'&&(r.params.confirm!==true||typeof r.params.attemptId!=='string'||!/^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i.test(r.params.attemptId)))fail('validation','请明确确认归档当前连接准备。');
 if(!READ_ONLY.has(r.method)&&!INTERNAL.has(r.method)&&!integer(r.expectedRevision))fail('conflict','状态已变化，请刷新后再确认。');
 if(r.method==='native.bump'&&!integer(r.expectedRevision))fail('conflict','原生配置需要当前版本。');
 return r;
}
export function canonical(value){if(Array.isArray(value))return value.map(canonical);if(object(value))return Object.fromEntries(Object.keys(value).sort().map(k=>[k,canonical(value[k])]));return value;}
