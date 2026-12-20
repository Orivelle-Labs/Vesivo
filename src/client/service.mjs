import { join,isAbsolute } from 'node:path';
import { mkdirSync,existsSync,readdirSync,unlinkSync,writeFileSync,chmodSync,rmSync,lstatSync } from 'node:fs';
import { createHash,randomUUID } from 'node:crypto';
import { ClientDatabase } from './database.mjs';
import { InboxMonitor,incomingTraffic,invalidateTraffic,readDeadline,hasReadWindow } from './inbox.mjs';
import { ConnectionDriver,READ_SCOPES,TOOL_SCOPES,LEGACY_TOOL_SCOPES,missingToolScopes } from './connection.mjs';
import { FeishuCli,runProcess,externalRuntimePaths,externalRuntimeState,EXTERNAL_PROFILE } from '../cli/adapter.js';
import { StateStore } from '../state/store.js';
import { MessagePoller } from '../messages/poller.js';
import { AgentRuntime, includesChat } from '../agent/runtime.mjs';
import { AgentError,policyDeadline } from '../agent/schema.mjs';
import { AgentTools } from './agent-tools.mjs';
import { AgentFeishuCli,validDocumentSource,wikiSourceNode } from '../cli/agent-adapter.mjs';
import { modelReady } from './native-model.mjs';
import { NATIVE_CREDENTIAL_TIMEOUT_MS } from './native-credentials.mjs';
import { bindingKey } from '../contracts.js';
import { ACTIONS,INTERNAL,READ_ONLY,ClientError,fail,integer,stableId,object,validateRequest,canonical } from './schema.mjs';

const hash=x=>createHash('sha256').update(typeof x==='string'?x:JSON.stringify(canonical(x))).digest('hex');
const STOPPED_PREPARATION_STATES=new Set(['cancelled','expired','declined_by_owner','needs_authorization','network_error','organization_blocked','capability_limited','security_confirmation_required']);
const PREPARATION_ARCHIVE_SETTLE_WAIT_MS=5000;
const PREPARATION_ARCHIVE_CREDENTIAL_WAIT_MS=NATIVE_CREDENTIAL_TIMEOUT_MS+1000;
const defaultConnection=()=>({profile:EXTERNAL_PROFILE,independentStorageAccepted:false,pendingIndependentConfirmation:true,assetState:'verified',configState:'missing',oauthState:'disconnected',identityState:'unverified',sessionId:null,attemptId:null,displayName:null,accountAlias:null,scopeGranted:[],scopeMissing:[],refresh:{issued:false,expiresAt:null,status:'not_verified'},readReady:false,sendAvailable:false,reason:null,canOpenBrowser:false,sharedStorageAccepted:false});
// Build 33 stored a permission only after an explicit per-chat change.
const readMode=p=>p?.readMode??(!p?'inherit':p.actions?.read_context?'custom':'off');
const supported=c=>c.chatType==='group'?c.chatMode==='group':c.chatType==='p2p'&&c.chatMode==='p2p'&&c.p2pTargetType==='user'&&/^ou_[A-Za-z0-9_-]+$/.test(c.p2pTargetId??'');
const safeError=k=>({kind:['validation','conflict','permission','auth','network','protocol','process','rate_limit','storage','unsupported','unknown'].includes(k)?k:'process',message:({auth:'本人登录不可用，请恢复连接或重新授权。',permission:'当前许可、平台权限或组织策略不允许此操作。',network:'网络连接失败，已有配置和数据已保留。',protocol:'连接组件返回了无法识别的结果，已停止本次操作。',rate_limit:'平台请求受限，本次额度已记录。',storage:'本机保存未完成，请检查数据目录的访问权限。',process:'操作已停止或连接组件不可用。',unknown:'操作结果仍待核对，请先恢复已有结果。'})[k]??'操作未完成，请检查当前状态。'});
const isDpopFailure=r=>typeof r?.subtype==='string'&&r.subtype.startsWith('dpop_');
const secureDpop=r=>typeof r?.tokenType==='string'&&r.tokenType.toLowerCase()==='dpop'&&r.dpopKeyStatus==='available'&&r.dpopKeyProvider==='software-file'&&r.dpopKeySecurityLevel==='L3';
// A permission error alone does not establish an organization policy decision.
const connectionFailureState=r=>r?.reason==='owner_declined'?'declined_by_owner':isDpopFailure(r)?'needs_authorization':r?.subtype==='challenge_required'?'security_confirmation_required':r?.kind==='network'?'network_error':r?.kind==='expired'?'expired':r?.kind==='permission'?'capability_limited':'needs_authorization';
const resultReason=r=>r?.reason==='owner_declined'?'本人未批准本次连接，不会自动重新发起。':isDpopFailure(r)?'Vesivo 独立连接的 DPoP 软件密钥或请求绑定未就绪，已停止。请本人核对当前独立连接；不会改用 Bearer 或自动重新生成、重试。':r?.subtype==='challenge_required'?'飞书要求本人完成安全确认。请在官方客户端或授权页面完成后恢复连接；已有配置和数据仍保留。':['missing_scope','token_scope_insufficient','app_scope_not_applied'].includes(r?.subtype)?'此项访问能力尚未获准，请核对平台授权范围；已获准能力和本机数据仍保留。':r?.subtype==='token_expired'||r?.kind==='expired'?'本人登录或本次授权已失效，请重新授权。已保存数据和原范围仍保留。':r?.kind==='permission'?'当前访问能力受限，请核对平台授权或安全要求；已有配置和数据仍保留。':safeError(r?.kind??'auth').message;

/** Product boundary used by the bundled runtime, not a phase-one developer command. */
export class ClientService {
 constructor({dataDir,cliPath,adapterFactory,runner=runProcess,now=Date.now,onState=()=>{},connectionDriver,credentialStore,registrationRequest,modelClient,modelMetadata=null,agentAdapterFactory,environment=process.env}={}) {
  if(!isAbsolute(cliPath??''))throw new TypeError('Managed absolute CLI path required');
  Object.assign(this,{dataDir,cliPath,now,onState,starting:true});this.persistence=new ClientDatabase(dataDir,{deferStartup:true});this.db=this.persistence.db;
  try{
  this.externalProfile=externalRuntimeState(dataDir,environment);this.feishuPaths=externalRuntimePaths(dataDir,'feishu');this.nodePaths=externalRuntimePaths(dataDir,'node');this.configDir=this.feishuPaths.config;
  // The native parent prepares these private directories before applying the
  // sandbox. A missing capability never creates or follows an external profile.
  this.configInstance=this.persistence.get('configInstance');if(!this.configInstance){this.configInstance=randomUUID();this.persistence.set('configInstance',this.configInstance);}
  this.profileInstance=this.persistence.get('externalProfileInstance');if(!this.profileInstance){this.profileInstance=randomUUID();this.persistence.set('externalProfileInstance',this.profileInstance);}
  this.connection=this.persistence.get('connection',defaultConnection());
  if(this.connection.profile===undefined){
   // Old attempts are audit history, never a request to read old shared secrets
   // or retry their possibly committed remote preparation in the new profile.
   this.persistence.set('legacySharedConnection',this.connection);this.persistence.set('legacySharedConfigInstance',this.configInstance);
   this.migratingIndependentProfile=true;this.persistence.set('paused',true);
   this.connection={...defaultConnection(),profile:'reconnect-required',reason:'原共享连接仅作为历史保留。请为 Vesivo 重新本人连接；不会读取或迁入旧配置、凭据，也不会重试旧准备。'};
  }else if(![EXTERNAL_PROFILE,'reconnect-required'].includes(this.connection.profile))fail('unsupported','该连接来自不支持的独立运行版本。');
  this.connection.profileInstance=this.profileInstance;
  this.connection.sharedStorageAccepted=false;
  this.adapterFactory=adapterFactory??(o=>new FeishuCli({binaryPath:o.cliPath,...o}));
  this.adapter=this.adapterFactory({cliPath,configDir:this.configDir,configInstance:this.configInstance,environment});
  this.driver=connectionDriver??new ConnectionDriver({cliPath,configDir:this.configDir,runner,now,credentialStore,request:registrationRequest,environment});
  this.connection.canOpenBrowser=false;
  if(['waiting_browser','polling'].includes(this.connection.oauthState)){this.connection.oauthState='needs_authorization';this.connection.reason='上次确认已中断。请先恢复已有登录，核对结果后再决定是否重新授权。';}
  if(this.connection.configState==='preparing'){this.connection.configState='recovery_required';this.connection.reason='上次连接准备结果未知，请先恢复现有结果，不能重复创建。';}
  // Opening the database is passive. Only the native startup signal can
  // revalidate a previous login, including an interrupted background check.
  this.startupHandled=false;
  if(['verified','restoring'].includes(this.connection.identityState)){this.connection.identityState='unverified';this.connection.reason='已有连接记录，恢复后核对本人身份。';}
  this.persistence.set('connection',this.connection);
  this.preferences=this.persistence.get('preferences',{appearance:'system',defaultMarker:false});
  this.paused=this.persistence.get('paused',true);this.sleeping=false;this.epoch=0;this.controllers=new Map();this.tasks=new Set();this.stores=new Map();this.closed=false;this.maintenance=false;this.stopping=false;this.connectionTask=null;this.ephemeral=null;
  this.modelMetadata=modelMetadata;this.modelClient=modelClient;
  this.agentTools=new AgentTools({db:this.db,adapter:agentAdapterFactory?agentAdapterFactory({cliPath,configDir:this.configDir,environment}):new AgentFeishuCli({binaryPath:cliPath,configDir:this.configDir,runner,environment}),messages:this.adapter,store:key=>this.store(key),context:()=>this.agentContext(),now});
  this.agent=new AgentRuntime({db:this.db,now,onChange:()=>this.changed(),model:modelClient,host:{context:()=>this.agentContext(),contactNames:()=>this.contactNames(),listMessages:(chatId,ids)=>this.store()?.listMessages(chatId,ids)??[],readGrants:()=>this.grants(),readWindow:p=>this.readWindow(p),assertBinding:signal=>this.assertCurrentBinding(signal),tools:this.agentTools.tools}});
  if(this.migratingIndependentProfile){
   this.revokeAll();this.agent.clearConfiguration(false);
   for(const row of this.db.prepare('SELECT account_key,chat_id,permission_json FROM permissions').all()){
    const p=JSON.parse(row.permission_json);Object.assign(p,{selected:false,paused:true,decision:'revoked',revision:(p.revision??0)+1,actions:Object.fromEntries(ACTIONS.map(name=>[name,false]))});this.db.prepare('UPDATE permissions SET permission_json=? WHERE account_key=? AND chat_id=?').run(JSON.stringify(p),row.account_key,row.chat_id);
   }
  }
  this.inbox=new InboxMonitor(this);
  this.persistence.completeStartup();this.starting=false;
  }catch(error){this.persistence.close();throw error;}
 }
 get revision(){return this.persistence.get('revision',0);}
 get activeKey(){return this.persistence.get('activeKey');}
 binding(){const key=this.activeKey;const row=key&&this.db.prepare('SELECT binding_json FROM accounts WHERE account_key=?').get(key);return row?JSON.parse(row.binding_json):null;}
 bump(){this.persistence.set('revision',this.revision+1);return this.revision;}
 changed(){
  if(this.closed)return;
  // A completed or failed challenge must never supply a URL to a later step.
  if(!['waiting_browser','polling'].includes(this.connection.oauthState))this.ephemeral=null;
  this.persistence.set('connection',this.connection);this.bump();if(!this.starting){this.onState(this.snapshot());this.inbox?.schedule();}
 }
 adapterForBinding(){return this.adapter;}
 independentReady(){return this.externalProfile.state==='ready'&&this.connection.profile===EXTERNAL_PROFILE&&this.connection.profileInstance===this.profileInstance&&this.connection.independentStorageAccepted===true;}
 verifiedConnection(){return this.connection.identityState==='verified'&&this.independentReady()&&secureDpop(this.connection.refresh);}
 requireExternalProfile(){if(this.externalProfile.state!=='ready')fail('unsupported','Vesivo 独立运行保护未就绪，连接已停止；不会使用本机其他程序的配置或登录。');}
 agentContext(){return {accountKey:this.activeKey,binding:this.binding(),verified:this.verifiedConnection(),paused:this.paused||this.maintenance||this.stopping,sleeping:this.sleeping,epoch:this.epoch,chats:this.chats(),scopeGranted:[...this.connection.scopeGranted],model:this.modelMetadata};}
 taskUsageView(task){const unknown=this.db.prepare("SELECT COALESCE(SUM(reserved_tokens),0) n FROM agent_calls WHERE task_id=? AND (status<>'completed' OR (usage_json IS NOT NULL AND json_extract(usage_json,'$.known')=0))").get(task.taskId).n;return {...task,usage:{...task.usage,unknownTokenReservations:Math.max(task.usage.unknownTokenReservations??0,unknown)}};}
 store(key=this.activeKey){
  if(!key)return null;if(this.stores.has(key))return this.stores.get(key);
  const row=this.db.prepare('SELECT binding_json FROM accounts WHERE account_key=?').get(key);if(!row)return null;
  const store=new StateStore({dbPath:join(this.dataDir,'accounts',key,'messages.sqlite'),binding:JSON.parse(row.binding_json),now:this.now});
  store.db.exec('PRAGMA secure_delete=ON');this.stores.set(key,store);return store;
 }
 globalRead(){
  const row=this.db.prepare("SELECT grant_json FROM grants WHERE account_key=? AND decision='allowed' AND json_extract(grant_json,'$.scope')='global' ORDER BY rowid DESC LIMIT 1").get(this.activeKey);
  return row?JSON.parse(row.grant_json):null;
 }
 chats(){if(!this.activeKey)return[];
  const global=this.globalRead(),active=readDeadline(global)>this.now();
  return this.db.prepare(`SELECT d.chat_json,p.permission_json FROM discovered d
  LEFT JOIN permissions p ON p.account_key=d.account_key AND p.chat_id=d.chat_id
  WHERE d.account_key=? ORDER BY d.chat_id`).all(this.activeKey).map(row=>{
  const c=JSON.parse(row.chat_json),p=row.permission_json===null?null:JSON.parse(row.permission_json);
  const selectable=supported(c),expired=p?.expiresAtMs!=null&&p.expiresAtMs<=this.now();
  // Keep the existing IPC field for agents. Only an absent row inherits the
  // default. Discovery must never replace a recorded refusal or grant a read.
  const included=selectable&&(p===null||p.selected===true&&p.decision==='allowed');
  const mode=readMode(p),actions={...Object.fromEntries(ACTIONS.map(x=>[x,false])),...p?.actions};
  actions.read_context=included&&(mode==='inherit'?active:mode==='custom'&&actions.read_context===true);
  return {chatId:c.chatId,chatType:c.chatType,chatMode:c.chatMode,name:c.name?.trim()||'未命名会话',selectable,
   ...(!selectable?{unsupportedReason:'仅支持可核实的个人私聊和普通群。'}:{}),
   ...(c.chatType==='group'&&typeof c.muted==='boolean'?{muted:c.muted}:{}),
   ...(included&&c.lastMessageAtMs?{lastMessageAtMs:c.lastMessageAtMs}:{}),
   ...(included&&c.activity?{activity:c.activity}:{}),selected:included,paused:p?.paused??false,marker:p?.marker??this.preferences.defaultMarker,
   actions,readMode:mode,permissionRevision:p?.revision??0,
   decision:expired?'expired':included?'allowed':p?.decision==='revoked'?'revoked':'denied',expiresAtMs:p?.expiresAtMs??null};
 });}
 permission(chatId){const row=this.activeKey&&this.db.prepare('SELECT permission_json FROM permissions WHERE account_key=? AND chat_id=?').get(this.activeKey,chatId);return row?JSON.parse(row.permission_json):null;}
 grants(chats){
  if(!this.activeKey)return[];
  const usageRows=this.db.prepare('SELECT * FROM usage WHERE grant_id=? ORDER BY chat_id');
  return this.db.prepare('SELECT * FROM grants WHERE account_key=? ORDER BY rowid DESC').all(this.activeKey).map(row=>{
   const g=JSON.parse(row.grant_json);
   const decision=row.decision==='allowed'&&readDeadline(g)<=this.now()?'expired':row.decision;
   let usage=usageRows.all(g.grantId).map(u=>({chatId:u.chat_id,windowsUsed:u.windows_used,requestsUsed:u.requests_used,lastStartedAtMs:u.last_started_ms}));
   if(g.scope==='global'){
    // Membership is live. Removing a chat must never delete its consumed allowance.
    g.chatIds=decision==='allowed'?(chats??this.chats()).filter(c=>c.selected&&c.readMode==='inherit').map(c=>c.chatId):[];
    const counters=new Map(usage.map(u=>[u.chatId,u]));
    usage=g.chatIds.map(chatId=>counters.get(chatId)??{chatId,windowsUsed:0,requestsUsed:0,lastStartedAtMs:null});
   }
   return {...g,accountAlias:'account-'+row.account_key.slice(0,12),decision,usage};
  });
 }
 contactNames(){
  const contacts=this.db.prepare("SELECT chat_json FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatType')='p2p'").all(this.activeKey);
  const names=new Map();
  for(const row of contacts){
   const contact=JSON.parse(row.chat_json);
   if(supported(contact)&&contact.name?.trim())names.set(contact.p2pTargetId,contact.name.trim());
  }
  return names;
 }
 // Project a bounded preview directly from local storage. No copy of the body
 // is saved in discovery metadata, and deleting a body removes its preview.
 activityPreviews(store,chats){
  const time=c=>c.lastMessageAtMs??c.activity.atMs;
  const active=chats.filter(c=>!c.muted&&c.activity&&(c.lastMessageAtMs||c.activity.kind==='message')).sort((a,b)=>time(b)-time(a)).slice(0,40);
  if(!active.length)return;
  const statement=store.db.prepare("SELECT message_json FROM messages WHERE account_key=? AND chat_id=? AND baseline=0 AND json_extract(message_json,'$.createTimeMs')=? ORDER BY first_seen_ms DESC LIMIT 1");
  const owner=this.binding()?.userOpenId;
  let names;
  for(const chat of active){
   const row=statement.get(store.accountKey,chat.chatId,time(chat));
   if(!row)continue;
   const m=JSON.parse(row.message_json);
   if(m.bodyDeleted||m.deleted||!m.text||m.msgType==='system')continue;
   chat.activity.preview=Array.from(m.text).slice(0,90).join('');
   if(store.classifyMessage(m)!=='peer')chat.activity.senderName='我';
   else if(chat.chatType==='group'){
    names??=this.contactNames();
    chat.activity.messageId=m.messageId;
    chat.activity.mentionedMe=!!owner&&!!m.mentionOpenIds?.includes(owner);
    chat.activity.senderName=names.get(m.sender?.id);
   }
  }
 }
 snapshot(){
  const s=this.activeKey?this.store():null;const count=(table,where='')=>s?s.db.prepare(`SELECT count(*) AS n FROM ${table} WHERE account_key=? ${where}`).get(s.accountKey).n:0;
  const agent=this.agent?.snapshot();
  if(agent){agent.policies=agent.policies.map(p=>({...p,usage:{...p.usage,unknownTokenReservations:p.reservedTokens??0}}));agent.tasks=agent.tasks.map(t=>this.taskUsageView(t));}
  const chats=this.chats(),grants=this.grants(chats);
  if(s&&this.verifiedConnection())this.activityPreviews(s,chats);
  const policyByChat=new Map(agent?.policies.map(p=>[p.chatId,p]));
  const chatIndex=new Map(chats.map(c=>[c.chatId,c]));
  const available=new Map(grants.filter(g=>g.decision==='allowed'&&readDeadline(g)>this.now()).map(g=>{
   const members=new Set(g.chatIds);
   return [g.grantId,new Set(g.usage.filter(u=>members.has(u.chatId)&&hasReadWindow(g,u.windowsUsed)).map(u=>u.chatId))];
  }));
  const ready=p=>{
   const c=chatIndex.get(p.chatId);
   return c?.selected&&!c.paused&&c.selectable&&c.decision==='allowed'&&(c.expiresAtMs===null||c.expiresAtMs>this.now())
    &&c.permissionRevision===p.chatRevision&&available.get(p.readGrantId)?.has(p.chatId);
  };
  const effective=agent?.enabled&&agent.status!=='paused'&&!this.paused&&!this.maintenance&&!this.stopping&&!this.sleeping&&this.verifiedConnection()&&modelReady(this.modelMetadata)?agent.policies.filter(p=>p.enabled&&!p.readBlocked&&!p.revoked&&!p.takenOver&&policyDeadline(p)>this.now()&&p.modelConsent&&p.modelFingerprint===this.modelMetadata.fingerprint&&ready(p)):[];
  const sendAvailable=this.connection.scopeGranted.includes('im:message.send_as_user')&&effective.some(p=>{
   if(agent.replySettings.delivery==='auto'&&p.actions.includes('reply')&&includesChat(agent.replySettings.scope,chatIndex.get(p.chatId)))return true;
   return agent.approvals.some(a=>a.toolName==='messages_reply'&&a.policyId===p.policyId&&a.policyVersion===p.version
    &&a.status==='approved'&&a.turn&&a.callId&&a.expiresAtMs>this.now());
  });
  const conn={...this.connection,scopeGranted:[...this.connection.scopeGranted],scopeMissing:[...this.connection.scopeMissing],refresh:{...this.connection.refresh},canOpenBrowser:!!this.ephemeral?.url&&this.ephemeral.expiresAtMs>this.now(),sendAvailable};
  if(conn.configState==='ready'&&conn.oauthState==='needs_authorization'&&conn.reason===safeError('auth').message)conn.reason='未找到有效登录，请授权飞书账号。';
  conn.readReady=this.verifiedConnection()&&conn.scopeGranted.includes('im:chat:read')&&conn.scopeGranted.includes('im:message')&&conn.scopeGranted.some(x=>['im:message.p2p_msg:get_as_user','im:message.group_msg:get_as_user'].includes(x));
  // Only public connection fields leave the service; binding candidates and device codes never do.
  delete conn.pendingBinding;delete conn.creationStarted;delete conn.pendingIndependentConfirmation;delete conn.profileInstance;delete conn.savedConfigurationAuthorization;
  const clientCount=(table,where='')=>this.activeKey?this.db.prepare(`SELECT count(*) n FROM ${table} WHERE account_key=? ${where}`).get(this.activeKey).n:0;
  const messageCount=count('messages'),bodyCount=count('messages',"AND json_type(message_json,'$.text')='text'");
  const traffic=s&&this.verifiedConnection()?incomingTraffic(s,this.now(),messageCount,bodyCount):undefined;
  return {schemaVersion:2,revision:this.revision,phase:3,autonomousEnabled:effective.length>0,writesEnabled:sendAvailable||effective.some(p=>p.actions.includes('calendar_create')&&this.connection.scopeGranted.some(s=>['calendar:calendar.event:create','calendar:calendar'].includes(s))),runtime:{inbox:this.inbox?.view(grants.find(g=>g.automatic&&g.decision==='allowed')),status:this.sleeping?'sleeping':this.paused?'paused':agent?.status==='running'?'running':this.controllers.size?'reading':'idle',paused:this.paused,sleeping:this.sleeping,activeReads:[...this.controllers.keys()].filter(x=>x.startsWith('read:')).length,nodeVersion:process.version,cliVersion:'1.0.100',externalProfile:{...this.externalProfile}},connection:conn,chats:chats.map(c=>({...c,takenOver:policyByChat.get(c.chatId)?.takenOver??false})),readGrants:grants,preferences:{...this.preferences},data:{messageCount,bodyCount,traffic,operationCount:count('operations'),unknownCount:count('operations',"AND status IN ('sending','unknown')"),taskCount:clientCount('agent_tasks'),workCount:agent?.workCount??0,memoryCount:clientCount('agent_memories','AND deleted=0'),proposalCount:clientCount('agent_memory_proposals',"AND coalesce(json_extract(memory_json,'$.disabled'),0)=0")},model:null,agent};
 }
 async handle(request,{internal=false}={}){
  let claimed=false;
  try{
   if(this.closed)fail('process','客户端已退出。');validateRequest(request,{internal});
   if(this.stopping&&!READ_ONLY.has(request.method)&&!['runtime.shutdown','runtime.sleep'].includes(request.method))fail('process','客户端正在退出，新的动作已停止。');
   if(this.maintenance&&!READ_ONLY.has(request.method)&&!['runtime.shutdown','runtime.sleep','runtime.wake','native.modelChanged'].includes(request.method)&&!(request.method==='runtime.pause'&&request.params.paused===true))fail('conflict','正在清理本机数据。清理完成前不能恢复活动、修改配置或下达新任务。');
   const {requestId,method,params,expectedRevision}=request;
   const isInternal=INTERNAL.has(method);const mutation=!READ_ONLY.has(method);
   if(mutation&&!isInternal||method==='native.bump'){
    const digest=hash({method,params});const previous=this.db.prepare('SELECT * FROM requests WHERE request_id=?').get(requestId);
    if(previous){if(previous.method!==method||previous.digest!==digest)fail('conflict','同一请求标识不能用于其他操作。');if(previous.status==='started')fail('conflict','这项操作仍在进行，请等待当前结果。');if(previous.status!=='complete')fail(previous.error_kind??'unknown','上次操作未完成，请刷新后用新的操作核对。');if(method==='connection.archivePreparation'&&this.connection.attemptId!==null)fail('conflict','当前连接准备已变化，旧归档请求不能作用于新的准备。');return {requestId,ok:true,revision:this.revision,data:this.snapshot(),duplicate:true};}
    this.persistence.transaction(()=>{if(expectedRevision!==this.revision)fail('conflict','状态已变化，请刷新后再确认。');this.db.prepare('INSERT INTO requests VALUES (?,?,?,?,?,?)').run(requestId,method,digest,'started',null,this.now());this.bump();});claimed=true;
   }
   const data=await this.dispatch(method,params);
   if(claimed)this.db.prepare("UPDATE requests SET status='complete' WHERE request_id=?").run(request.requestId);
   return {requestId:request.requestId,ok:true,revision:this.revision,data:data??this.snapshot()};
  }catch(e){const known=e instanceof ClientError||e instanceof AgentError;const kind=known?e.kind:'storage';if(claimed&&!this.closed)this.db.prepare("UPDATE requests SET status='failed',error_kind=? WHERE request_id=?").run(kind,request.requestId);return {requestId:stableId(request?.requestId)?request.requestId:'invalid',ok:false,revision:this.closed?0:this.revision,error:known?{kind:e.kind,message:e.message}:safeError(kind)};}
 }
 requireIdentity(){this.requireExternalProfile();if(!this.verifiedConnection()||!this.activeKey)fail('auth','请先为 Vesivo 独立连接并核对本人身份及 DPoP 保护。');}
 async requireDpop(context){
  if(typeof this.driver.requireDpop!=='function')fail('unsupported','独立连接尚不能核对 DPoP 保护。');
  const result=await this.driver.requireDpop(context.signal,{checkOnly:context.startup===true});
  if(!this.current(context.epoch,context.session)||context.signal.aborted)return false;
  if(!result.ok){this.loginFailure(result);return false;}
  return true;
 }
 stop(){
  this.inbox?.cancel();this.epoch++;for(const c of this.controllers.values())c.abort();
  this.agent?.stop();this.modelClient?.cancelAll?.();this.ephemeral=null;
  if(this.connection.identityState==='restoring')this.connection.identityState='unverified';
  if(['preparing','remote_created_local_pending'].includes(this.connection.configState))this.connection.configState='recovery_required';
  if(['waiting_browser','polling'].includes(this.connection.oauthState))this.connection.oauthState='cancelled';
 }
 async settle(){await Promise.allSettled([...this.tasks]);await this.agent?.settle();}
 track(task){this.tasks.add(task);task.finally(()=>this.tasks.delete(task)).catch(()=>{});return task;}
 loginFailure(r){
  if(this.connection.identityState==='restoring')this.connection.identityState='unverified';
  this.connection.oauthState=connectionFailureState(r);this.connection.reason=resultReason(r);
  if(r?.missingScopes)this.connection.scopeMissing=r.missingScopes;
  this.changed();
 }
 launchConnection(task,context){
  this.connectionTask=this.track(task.catch(e=>{
   if(!this.current(context.epoch,context.session))return;
   if(this.connection.configState==='ready'){this.loginFailure(e);return;}
   if(this.connection.creationStarted)this.connection.configState='recovery_required';
   this.connection.oauthState=connectionFailureState(e);
   this.connection.reason=resultReason(e)+' 已保留同一准备记录，请先恢复已有结果。';this.changed();
  }).finally(()=>{this.connectionTask=null;}));
 }
 restoreAtStartup(){
  if(this.startupHandled)return;
  this.startupHandled=true;
  const c=this.connection;
  if(this.connectionTask||this.sleeping||!this.independentReady()||c.assetState!=='verified'||c.configState!=='ready'
   ||c.identityState!=='unverified'||!['complete','partial','network_error'].includes(c.oauthState)
   ||!this.activeKey||!this.binding()||c.pendingBinding||c.pendingIndependentConfirmation
   ||Object.hasOwn(c,'savedConfigurationAuthorization')||!secureDpop(c.refresh))return;
  // Never enter preparation or browser authorization on a background retry.
  if(!this.hasConfigurationEntry()){
   c.oauthState='needs_authorization';c.reason='本机飞书配置缺失，请重新连接。';this.changed();return;
  }
  const controller=new AbortController(),session=randomUUID();
  const context={epoch:this.epoch,session,signal:controller.signal,startup:true};
  this.controllers.set('connection',controller);
  c.sessionId=session;c.identityState='restoring';c.reason=null;this.changed();
  this.launchConnection(this.restoreIdentity(context),context);
 }
 async restoreIdentity(context){
  try{if(await this.requireDpop(context))await this.identifyConnection(context);}
  finally{if(this.controllers.get('connection')?.signal===context.signal)this.controllers.delete('connection');}
 }
 async dispatch(method,p){
  if(/^(agent\.|tasks\.|memory\.|approvals\.)/.test(method)){const data=await this.agent.handle(method,p);if(method==='tasks.get')return this.taskUsageView(data);if(method==='tasks.list'||method==='tasks.work')return{...data,tasks:data.tasks.map(t=>this.taskUsageView(t))};return READ_ONLY.has(method)?data:this.snapshot();}
  switch(method){
   case 'snapshot':return this.snapshot();
   case 'runtime.startup':this.restoreAtStartup();break;
   case 'connection.prepare':{
    this.requireExternalProfile();if(p.acceptIndependentStorage!==true)fail('permission','连接需要本人同意 Vesivo 独立保存配置与登录。');
    const probe=join(this.configDir,'.write-probe');writeFileSync(probe,'',{mode:0o600});unlinkSync(probe);
    this.connection.profile=EXTERNAL_PROFILE;this.connection.independentStorageAccepted=true;this.connection.sharedStorageAccepted=false;if(existsSync(join(this.configDir,'config.json')))this.connection.configState='ready';this.connection.reason=null;this.changed();break;
   }
   case 'connection.start':{
    if(!['create','restore'].includes(p.mode))fail('validation','请选择新连接或恢复。');
    this.requireExternalProfile();if(!this.independentReady())fail('permission','请先阅读并同意 Vesivo 独立存储说明。');
    if(this.connectionTask)fail('conflict','当前连接仍在进行。');
    const preparationRecovery=['preparing','remote_created_local_pending','recovery_required'].includes(this.connection.configState),savedAuthorization=Object.hasOwn(this.connection,'savedConfigurationAuthorization');
    if((preparationRecovery||savedAuthorization)&&(this.connection.creationStarted!==true||!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(this.connection.attemptId??'')))fail('unknown','当前准备记录无法确认，已有配置与恢复材料保留，不开始新的准备或授权。');
    const incompletePreparation=preparationRecovery&&this.connection.creationStarted===true;
    if(p.mode==='create'&&incompletePreparation&&!savedAuthorization)fail('permission','本次准备尚未恢复，请先核对已有结果，不重新创建或重置配置。');
    const restoreSaved=p.mode==='restore'&&(savedAuthorization||incompletePreparation&&this.hasConfigurationEntry());
    this.stop();const epoch=this.epoch,session=randomUUID(),controller=new AbortController();this.controllers.set('connection',controller);
    this.connection.sessionId=session;this.connection.oauthState='polling';this.connection.identityState='unverified';this.changed();
    if(restoreSaved){
     try{await this.inspectSavedPreparation({epoch,session,signal:controller.signal},true);}
     finally{if(this.controllers.get('connection')===controller)this.controllers.delete('connection');}break;
    }
    if(p.mode==='restore'&&(!this.connection.attemptId||existsSync(join(this.configDir,'config.json')))){
     await this.restoreIdentity({epoch,session,signal:controller.signal});break;
    }
    this.launchConnection((async()=>{
     try{
      if(savedAuthorization&&!await this.inspectSavedPreparation({epoch,session,signal:controller.signal},false))return;
      if(!savedAuthorization&&!existsSync(join(this.configDir,'config.json'))){
       const recovering=!!this.connection.creationStarted&&!!this.connection.attemptId;
       this.connection.configState='preparing';this.connection.attemptId??=randomUUID();this.connection.creationStarted=true;this.changed();
       const r=await this.driver.createConfiguration({
        attemptId:this.connection.attemptId,recoverOnly:recovering,signal:controller.signal,
        onUrl:(url,expiresAtMs=this.now()+600000)=>{
         if(!this.current(epoch,session))return;
         this.ephemeral={url,expiresAtMs};this.connection.oauthState='waiting_browser';this.changed();
        },
        onRemoteCreated:()=>{
         if(!this.current(epoch,session))return;
         this.ephemeral=null;this.connection.configState='remote_created_local_pending';this.connection.oauthState='polling';this.changed();
        }
       });
       if(!this.current(epoch,session))return;
       if(r.exitCode!==0||r.aborted||r.spawnError||r.timedOut){this.connection.configState='recovery_required';this.connection.oauthState='needs_authorization';this.connection.reason='连接准备结果待恢复。不会重复创建或重置配置；请先恢复已有结果。';this.changed();return;}
       this.connection.configState='ready';this.ephemeral=null;this.connection.oauthState='polling';this.changed();
      }
      if(!await this.requireDpop({epoch,session,signal:controller.signal}))return;
      if(savedAuthorization&&!await this.inspectSavedPreparation({epoch,session,signal:controller.signal},false))return;
      this.connection.configState='ready';
      const r=await this.driver.beginLogin(controller.signal);if(!this.current(epoch,session))return;
      if(!r.ok){this.loginFailure(r);return;}
      if(r.type==='pending'){this.ephemeral={deviceCode:r.deviceCode,url:r.url,expiresAtMs:this.now()+r.expiresIn*1000};this.connection.oauthState='waiting_browser';this.connection.reason=null;this.changed();}
      else await this.applyLogin(r,{epoch,session,signal:controller.signal});
     }finally{if(this.controllers.get('connection')===controller)this.controllers.delete('connection');}
    })(),{epoch,session});break;
   }
   case 'connection.openBrowser':{
    if(!this.ephemeral?.url||this.ephemeral.expiresAtMs<=this.now())fail('auth','当前浏览器确认已过期，请先恢复已有结果。');
    // Publish the claimed revision before native window creation. A concurrent
    // cancel or retry must still have it if the window fails to open.
    const snapshot=this.snapshot();this.onState(snapshot);
    return {snapshot,effect:{openOfficialUrl:this.ephemeral.url}};
   }
   case 'connection.authorizeTools':{
    this.requireIdentity();if(p.confirm!==true||!Array.isArray(p.capabilities)||!p.capabilities.length||p.capabilities.length>6||new Set(p.capabilities).size!==p.capabilities.length||p.capabilities.some(x=>!Object.hasOwn(TOOL_SCOPES,x)))fail('validation','请选择明确的工具能力并确认申请范围。');
    if(this.connectionTask)fail('conflict','当前连接确认仍在进行。');
    this.stop();const epoch=this.epoch,session=randomUUID(),controller=new AbortController();this.controllers.set('connection',controller);this.connection.sessionId=session;this.connection.identityState='unverified';this.connection.oauthState='polling';this.changed();
    const toolScopeList=[...Object.values(TOOL_SCOPES).flat(),...LEGACY_TOOL_SCOPES];const scopes=[...new Set([...READ_SCOPES,...this.connection.scopeGranted.filter(s=>toolScopeList.includes(s)),...missingToolScopes(p.capabilities,this.connection.scopeGranted)])];
    this.launchConnection((async()=>{try{const r=await this.driver.beginLogin(controller.signal,scopes);if(!this.current(epoch,session))return;if(!r.ok){this.loginFailure(r);return;}if(r.type==='pending'){this.ephemeral={deviceCode:r.deviceCode,url:r.url,expiresAtMs:this.now()+r.expiresIn*1000};this.connection.oauthState='waiting_browser';this.connection.reason=null;this.changed();}else await this.applyLogin(r,{epoch,session,signal:controller.signal});}finally{if(this.controllers.get('connection')===controller)this.controllers.delete('connection');}})(),{epoch,session});break;
   }
   case 'connection.complete':{
    if(this.connectionTask)fail('conflict','正在等待当前连接结果。');
    if(this.connection.configState!=='ready'||this.connection.oauthState!=='waiting_browser')fail('conflict','当前没有待核对的飞书授权。');
    if(!this.ephemeral?.deviceCode||this.ephemeral.expiresAtMs<=this.now()){this.connection.oauthState='expired';this.changed();fail('auth','当前授权已过期，请先恢复已保存的登录。');}
    const epoch=this.epoch,session=this.connection.sessionId,code=this.ephemeral.deviceCode,c=new AbortController();this.controllers.set('connection',c);this.connection.oauthState='polling';this.changed();
    this.launchConnection((async()=>{try{
     const context={epoch,session,signal:c.signal},savedAuthorization=Object.hasOwn(this.connection,'savedConfigurationAuthorization');
     if(savedAuthorization){if(!await this.inspectSavedPreparation(context,false))return;if(!await this.requireDpop(context))return;if(!await this.inspectSavedPreparation(context,false))return;}
     const r=await this.driver.completeLogin(code,c.signal);if(!this.current(epoch,session))return;if(!r.ok){this.loginFailure(r);return;}
     if(savedAuthorization&&!await this.inspectSavedPreparation(context,false))return;
     await this.applyLogin(r,context);
    }finally{if(this.controllers.get('connection')===c)this.controllers.delete('connection');}})(),{epoch,session});break;
   }
   case 'connection.confirmIdentity':{
    const binding=this.connection.pendingBinding;if(!binding||this.connection.identityState!=='awaiting_confirmation')fail('auth','没有待确认的本人身份。');
    this.stop();const key=bindingKey(binding);this.db.prepare('INSERT OR IGNORE INTO accounts VALUES (?,?)').run(key,JSON.stringify(binding));this.persistence.set('activeKey',key);delete this.connection.pendingBinding;delete this.connection.pendingIndependentConfirmation;this.connection.identityState='verified';this.connection.accountAlias='account-'+key.slice(0,12);this.connection.reason=null;this.changed();break;
   }
   case 'connection.cancel':this.stop();this.connection.oauthState='cancelled';this.connection.canOpenBrowser=false;this.connection.identityState='unverified';delete this.connection.pendingBinding;this.connection.reason='已停止本次引导。取消不会撤销飞书服务端授权。';this.changed();break;
   case 'connection.archivePreparation':return this.archivePreparation(p);
   case 'connection.disconnect':this.stop();this.revokeAll();this.agent.clearConfiguration(false);this.paused=true;this.persistence.set('paused',true);this.connection.identityState='unverified';this.connection.oauthState='disconnected';delete this.connection.pendingBinding;this.connection.reason='本地连接已暂停，数据保留；未执行平台退出或撤权。';this.changed();break;
   case 'chats.discover':return this.discover(p);
   case 'chats.update':this.updateChat(p);break;
   case 'documents.resolveWiki':return this.resolveWiki(p);
   case 'reading.inbox':this.startInbox(p);break;
   case 'reading.pause':{
    if(!stableId(p.grantId)||typeof p.paused!=='boolean')fail('validation','收信开关无效。');
    this.requireIdentity();
    const grant=this.globalRead();
    if(!grant?.automatic||grant.grantId!==p.grantId||readDeadline(grant)<=this.now())fail('conflict','收信授权已变化。');
    if(!p.paused&&(this.paused||this.sleeping))fail('permission','请先恢复活动。');
    // Keep the cursor, original cutoff, policy and counters on this grant.
    grant.collectionPaused=p.paused;
    this.db.prepare("UPDATE grants SET grant_json=? WHERE grant_id=? AND account_key=? AND decision='allowed'")
      .run(JSON.stringify(grant),grant.grantId,this.activeKey);
    if(p.paused){
     this.inbox.cancel();
     for(const row of this.db.prepare("SELECT run_id FROM runs WHERE grant_id=? AND status='running'").all(grant.grantId))
      this.controllers.get('read:'+row.run_id)?.abort();
    }
    this.changed();break;
   }
   case 'reading.grant':this.createGrant(p);break;
   case 'reading.revoke':
    if(!stableId(p.grantId))fail('validation','读取许可标识无效。');
    this.requireIdentity();this.stop();
    this.persistence.transaction(()=>{
     this.agent.removeInboxPolicy(p.grantId);
     this.db.prepare("UPDATE grants SET decision='revoked' WHERE grant_id=? AND account_key=?").run(p.grantId,this.activeKey);
     this.agent.syncReadPolicies();
    });
    this.changed();this.agent.kick();break;
   case 'reading.run':return this.readWindow(p);
   case 'runtime.pause':if(typeof p.paused!=='boolean')fail('validation','暂停状态无效。');if(p.paused)this.stop();this.paused=p.paused;this.persistence.set('paused',p.paused);if(!p.paused)this.agent.kick();this.changed();break;
   case 'preferences.save':
    if(!['light','dark','system'].includes(p.appearance)||typeof p.defaultMarker!=='boolean'||
       (p.automaticUpdates!==undefined && typeof p.automaticUpdates!=='boolean'))fail('validation','偏好设置无效。');
    this.preferences={...this.preferences,...p};
    this.persistence.set('preferences',this.preferences);this.changed();break;
   case 'data.messages':{
    if(typeof p.chatId!=='string'||!integer(p.offset??0)||!integer(p.limit??50,1,100))fail('validation','消息查看范围无效。');const s=this.store();if(!s)return{messages:[],total:0};
    const rows=s.listMessages(p.chatId),group=this.chats().find(chat=>chat.chatId===p.chatId)?.chatType==='group',owner=this.binding()?.userOpenId;
    // Resolve names from this account's existing contacts. Never send member IDs to the view.
    const names=group?this.contactNames():new Map();
    if(group){
     let n=0;
     for(const m of rows)if(m.source==='peer'&&m.sender?.id&&!names.has(m.sender.id))names.set(m.sender.id,'群成员 '+ ++n);
    }
    rows.sort((a,b)=>b.createTimeMs-a.createTimeMs||b.firstSeenMs-a.firstSeenMs);
    return{messages:rows.slice(p.offset??0,(p.offset??0)+(p.limit??50)).map(({sender,firstSeenMs,mentionOpenIds,...rest})=>{
     const mentionedMe=group&&!!owner&&!!mentionOpenIds?.includes(owner);
     return {...rest,...(group&&rest.source==='peer'?{senderName:names.get(sender?.id)||'群成员',mentionedMe}:{}),
      eligibleForReply:rest.eligibleForReply&&(!group||mentionedMe)};
    }),total:rows.length};
   }
   case 'data.operations':{
    if(!integer(p.offset??0)||!integer(p.limit??50,1,100))fail('validation','执行记录查看范围无效。');
    const rows=this.store()?.listOperations()??[];
    return {operations:rows.slice(p.offset??0,(p.offset??0)+(p.limit??50)).map(o=>({operationId:o.operationId,chatId:o.chatId,parentMessageId:o.parentMessageId,uuid:o.uuid,status:o.status,platformMessageId:o.platformMessageId,createdAtMs:o.createdAtMs,updatedAtMs:o.updatedAtMs,bodyDeleted:o.bodyDeleted===true})),total:rows.length};
   }
   case 'data.deleteBodies':this.maintenance=true;try{this.stop();this.paused=true;this.persistence.set('paused',true);this.changed();await this.settle();this.deleteBodies();this.changed();}finally{this.maintenance=false;}break;
   case 'data.clearConfiguration':if(p.confirm!=='CLEAR_LOCAL_CONFIGURATION')fail('permission','请明确确认清除本地配置。');await this.clearConfiguration(false);break;
   case 'data.eraseAll':if(p.confirm!=='ERASE_ALL_LOCAL_DATA')fail('permission','请明确确认彻底清除的后果。');await this.clearConfiguration(true);break;
   case 'native.bump':this.changed();break;
   case 'native.modelChanged':{
    if(p.model!==null&&(!object(p.model)||Object.keys(p.model).some(k=>!['fingerprint','keyConfigured','ready','protocol','hardOutputTokenLimit','requiresReportedUsage'].includes(k))||!/^[a-f0-9]{64}$/.test(p.model.fingerprint??'')||!['openai-chat-completions','openai-responses','chatgpt','codex-app-server','codex-cli',undefined].includes(p.model.protocol)||typeof(p.model.ready??p.model.keyConfigured)!=='boolean'||['ready','keyConfigured','hardOutputTokenLimit','requiresReportedUsage'].some(k=>Object.hasOwn(p.model,k)&&typeof p.model[k]!=='boolean')||p.model.protocol==='codex-cli'&&p.model.ready!==false||['chatgpt','codex-app-server'].includes(p.model.protocol)&&(typeof p.model.ready!=='boolean'||p.model.hardOutputTokenLimit!==false||p.model.requiresReportedUsage!==true||Object.hasOwn(p.model,'keyConfigured'))))fail('validation','原生模型元数据无效。');
    this.stop();this.modelMetadata=p.model;this.changed();break;
   }
   case 'runtime.sleep':await this.sleep();break;
   case 'runtime.wake':await this.wake();break;
   case 'runtime.prepareUpdate':
    // Check and close admission in one worker turn. Never persist a pause for an update.
    if(this.sleeping || this.maintenance || this.stopping || this.tasks.size || this.controllers.size ||
       this.connectionTask || this.ephemeral || this.inbox?.running || this.agent?.active ||
       this.agent?.pending.size || this.agent?.controllers.size ||
       this.db.prepare("SELECT 1 FROM requests WHERE status='started' LIMIT 1").get())
      fail('conflict','仍有活动正在进行，请稍后再安装更新。');
    this.maintenance=true;
    this.inbox?.cancel();
    return {ready:true};
   case 'runtime.shutdown':this.stop();await this.settle();break;
   default:fail('unsupported','当前客户端未开放该操作。');
  }
 }
 hasConfigurationEntry(){
  try{lstatSync(join(this.configDir,'config.json'));return true;}catch(error){if(error.code==='ENOENT')return false;fail('storage','无法核对现有独立配置，未开始新的准备。');}
 }
 async inspectSavedPreparation(context,publish,identity){
  if(typeof this.driver.inspectSavedConfiguration!=='function')fail('unsupported','当前组件不能在本机核对已保存的内部配置。');
  const attemptId=this.connection.attemptId,revision=this.revision,expected=this.connection.savedConfigurationAuthorization;
  const r=await this.driver.inspectSavedConfiguration();
  if(!this.current(context.epoch,context.session)||context.signal.aborted)return false;
  if(this.connection.attemptId!==attemptId||this.revision!==revision)fail('conflict','核对期间状态已变化，未恢复内部配置或发起授权。');
  if(!r?.ok||!/^[a-f0-9]{64}$/.test(r.fingerprint??'')||expected!==undefined&&expected!==r.fingerprint||identity&&r.appId!==identity.appId){
   this.connection.configState='recovery_required';this.connection.oauthState='needs_authorization';this.connection.reason='已有独立内部配置不完整、已变化或无法在本机核对。旧准备与安全材料保留；不会重新创建、重置配置或开始授权。';this.changed();fail('storage',this.connection.reason);
  }
  if(publish){
   this.connection.savedConfigurationAuthorization=r.fingerprint;this.connection.configState='ready';this.connection.oauthState='needs_authorization';this.connection.identityState='unverified';this.connection.pendingIndependentConfirmation=true;delete this.connection.pendingBinding;
   this.connection.reason='已恢复本机配置，请授权飞书账号。';this.changed();
  }
  return true;
 }
 assertArchivablePreparation(attemptId){
  if(this.closed||this.stopping||this.sleeping)fail('process','当前本机活动尚不能归档连接准备。');
  if(this.connection.profile!==EXTERNAL_PROFILE||this.connection.profileInstance!==this.profileInstance||this.connection.independentStorageAccepted!==true||this.connection.sharedStorageAccepted!==false)fail('permission','仅可归档本人已接受的 Vesivo 独立连接准备。');
  if(this.connection.attemptId!==attemptId)fail('conflict','当前连接准备已变化，请刷新后核对。');
  if(Object.hasOwn(this.connection,'savedConfigurationAuthorization'))fail('permission','本次准备已保存过内部配置，不能归档或重新创建。当前配置与旧恢复材料均保留待核对。');
  if(this.connection.creationStarted!==true||this.connection.configState!=='recovery_required'||this.connection.identityState!=='unverified'||!STOPPED_PREPARATION_STATES.has(this.connection.oauthState))fail('permission','仅可归档已经停止、尚未保存配置的连接准备。已有结果应先恢复。');
  try{lstatSync(join(this.configDir,'config.json'));}catch(error){if(error.code==='ENOENT')return;fail('storage','无法确认当前独立配置是否已保存，未归档准备。');}
  fail('permission','当前独立配置已经存在，请恢复已有连接，不归档准备。');
 }
 async waitForPreparationArchive(operation,timeoutMs){
  let timer;try{return await Promise.race([Promise.resolve().then(operation),new Promise((_,reject)=>{timer=setTimeout(()=>reject(Error('Local preparation wait expired')),timeoutMs);})]);}
  catch{fail('storage','本次准备尚未安全收敛或恢复项无法核对，未归档。旧恢复材料已保留，请稍后核对。');}
  finally{clearTimeout(timer);}
 }
 async archivePreparation({attemptId}){
  this.assertArchivablePreparation(attemptId);
  this.maintenance=true;
  try{
   this.stop();this.paused=true;this.persistence.set('paused',true);this.agent.storage.set('enabled',false);this.changed();
   const epoch=this.epoch,revision=this.revision,sessionId=this.connection.sessionId;
   const current=()=>{if(this.epoch!==epoch||this.revision!==revision||this.connection.sessionId!==sessionId)fail('conflict','归档期间状态已变化，旧准备未解除。');this.assertArchivablePreparation(attemptId);};
   await this.waitForPreparationArchive(()=>this.settle(),PREPARATION_ARCHIVE_SETTLE_WAIT_MS);current();
   if(this.tasks.size||this.controllers.size||this.connectionTask)fail('storage','当前连接活动尚未收敛，未归档准备。');
   if(typeof this.driver.classifyPreparation!=='function')fail('unsupported','当前组件不能安全核对准备恢复项，未归档。');
   const stage=await this.waitForPreparationArchive(()=>this.driver.classifyPreparation(attemptId),PREPARATION_ARCHIVE_CREDENTIAL_WAIT_MS);current();
   if(stage==='created')fail('permission','本次准备已取得应用凭据，请恢复同一准备；不会归档或重新创建。');
   if(stage!=='awaiting_browser')fail('unknown','本次准备的恢复项不完整或结果无法确认，未归档。请保留原记录并核对；不会重新发起。');
   const archives=this.persistence.get('preparationArchives',[]);
   if(!Array.isArray(archives)||archives.some(item=>!object(item)||typeof item.attemptId!=='string'||item.attemptId===attemptId))fail('storage','原准备归档记录无法确认，当前恢复项已保留。');
   const archived={attemptId,sessionId,profile:EXTERNAL_PROFILE,configState:this.connection.configState,oauthState:this.connection.oauthState,recoveryStage:'awaiting_browser',archivedAtMs:this.now(),remoteOutcome:'unknown'};
   const next={...this.connection,configState:'missing',oauthState:'disconnected',identityState:'unverified',sessionId:null,attemptId:null,canOpenBrowser:false,pendingIndependentConfirmation:true,reason:'本次准备已在本机归档，旧恢复材料保留，飞书远端结果未确认。尚未开始新的准备；再次开始需要本人单独决定。'};
   delete next.creationStarted;delete next.pendingBinding;
   this.persistence.transaction(()=>{current();this.persistence.set('preparationArchives',[...archives,archived]);this.persistence.set('connection',next);this.bump();});
   this.connection=next;this.ephemeral=null;this.onState(this.snapshot());return this.snapshot();
  }finally{this.maintenance=false;}
 }
 current(epoch,session){return !this.closed&&this.epoch===epoch&&this.connection.sessionId===session;}
 async applyLogin(r,context){
  this.ephemeral=null;this.connection.oauthState=r.missing.length?'partial':'complete';this.connection.displayName=r.displayName;this.connection.scopeGranted=r.granted;this.connection.scopeMissing=r.missing;this.connection.refresh={issued:r.refreshIssued,expiresAt:r.expiresAt,status:'reported'};this.changed();await this.identifyConnection(context,r.userOpenId);
 }
 async identifyConnection({epoch,session,signal,startup},expectedOpenId){
  const r=await this.adapter.identify({signal});if(!this.current(epoch,session)||signal?.aborted)return;
  if(!r?.ok||r.identity!=='user'){this.connection.identityState='unverified';this.loginFailure(r);return;}
  if(Object.hasOwn(this.connection,'savedConfigurationAuthorization')&&!await this.inspectSavedPreparation({epoch,session,signal},false,{appId:r.data?.appId}))return;
  if(!secureDpop(r.data)){this.connection.identityState='unverified';this.loginFailure({kind:'auth',subtype:'dpop_required'});return;}
  const b={platform:'feishu',tenantId:r.data.tenantId,appId:r.data.appId,userOpenId:r.data.userOpenId,configInstance:this.configInstance};const key=bindingKey(b);
  if(expectedOpenId&&b.userOpenId!==expectedOpenId){this.stop();this.connection.identityState='mismatch';this.connection.reason='网页确认与当前本人身份不一致，请重新核对。';this.changed();return;}
  this.connection.configState='ready';delete this.connection.savedConfigurationAuthorization;this.connection.scopeGranted=r.data.scopes??this.connection.scopeGranted;this.connection.scopeMissing=READ_SCOPES.filter(x=>!this.connection.scopeGranted.includes(x));this.connection.refresh={issued:!!r.data.refreshTokenPresent,expiresAt:r.data.refreshExpiresAt??null,status:'local_metadata',accessExpiresAt:r.data.accessExpiresAt??null,tokenType:r.data.tokenType??null,dpopKeyStatus:r.data.dpopKeyStatus??null,dpopKeyProvider:r.data.dpopKeyProvider??null,dpopKeySecurityLevel:r.data.dpopKeySecurityLevel??null};
  if(typeof r.data.displayName==='string')this.connection.displayName=r.data.displayName;
  else if(this.activeKey!==key&&!expectedOpenId)this.connection.displayName=null;
  this.connection.oauthState=this.connection.scopeMissing.length?'partial':'complete';this.connection.reason=null;
  if(this.activeKey&&this.activeKey!==key){this.stop();this.revokeAll();this.paused=true;this.persistence.set('paused',true);this.connection.reason='检测到不同账号，旧选择和许可已停止。确认后为此账号建立独立范围。';}
  this.connection.pendingBinding=b;this.connection.accountAlias='account-'+key.slice(0,12);this.connection.identityState=this.activeKey===key&&!this.connection.pendingIndependentConfirmation?'verified':'awaiting_confirmation';
  if(this.connection.identityState==='verified')delete this.connection.pendingBinding;
  this.changed();
  // An actual user_info plus current CLI configuration established the restored app identity.
  // Cleanup of our redundant recovery item is optional; failure never drops the connection.
  if(!startup)try{await this.driver.finalizeConfiguration?.({attemptId:this.connection.attemptId,appId:b.appId});}catch{}
  if(this.current(epoch,session)&&this.connection.identityState==='verified'){this.agent.recheckInbox();this.agent.kick();}
 }
 async assertCurrentBinding(signal){
  this.requireIdentity();const expected=this.activeKey;const r=await this.adapter.identify({signal});if(signal?.aborted)fail('process','操作已取消。');
  if(!r?.ok||r.identity!=='user'){this.connection.reason=resultReason(r);if(r?.kind==='auth')this.connection.identityState='unverified';this.changed();fail(r?.kind??'auth',resultReason(r));}
  if(!secureDpop(r.data)){this.connection.identityState='unverified';this.loginFailure({kind:'auth',subtype:'dpop_required'});fail('auth',this.connection.reason);}
  const actual=bindingKey({platform:'feishu',...r.data,configInstance:this.configInstance});
  if(actual!==expected){this.stop();this.revokeAll();this.connection.identityState='mismatch';this.connection.reason='当前账号绑定已改变，旧范围已停止。';this.changed();fail('auth','账号绑定已改变，请恢复连接并确认本人身份。');}
  const scopes=Array.isArray(r.data.scopes)?r.data.scopes:[];
  if(JSON.stringify(scopes)!==JSON.stringify(this.connection.scopeGranted)){this.connection.scopeGranted=scopes;this.connection.scopeMissing=READ_SCOPES.filter(x=>!scopes.includes(x));this.connection.oauthState=this.connection.scopeMissing.length?'partial':'complete';this.changed();}
 }
 async resolveWiki(p){
  this.requireIdentity();const nodeToken=wikiSourceNode(p.sourceUrl);
  if(p.confirm!==true||!nodeToken)fail('validation','请明确选择一个规范的飞书知识库链接。');
  const controller=new AbortController(),epoch=this.epoch,key=this.activeKey,id='document:'+randomUUID();
  const current=()=>{if(controller.signal.aborted||epoch!==this.epoch||key!==this.activeKey||this.sleeping||this.maintenance||this.stopping)fail('process','资料解析已取消。');this.requireIdentity();if(!this.connection.scopeGranted.includes('wiki:node:read'))fail('permission','请先为当前本人连接授权知识库节点读取能力。');};
  current();this.controllers.set(id,controller);
  return this.track((async()=>{try{
   await this.assertCurrentBinding(controller.signal);current();
   const r=await this.agentTools.adapter.resolveWiki({sourceUrl:p.sourceUrl,signal:controller.signal,assertAuthorized:current});current();
   if(!r?.ok)fail(r?.kind??'protocol',r?.kind==='unsupported'?'该知识库节点不是当前支持的新版文档。':safeError(r?.kind??'protocol').message);
   const d=r.data;if(!object(d)||d.sourceType!=='wiki'||d.sourceUrl!==p.sourceUrl||d.nodeToken!==nodeToken||!validDocumentSource(d.documentId,d.sourceUrl)||typeof d.title!=='string'||d.title.length>1000)fail('protocol','资料解析未返回可核对的文档来源。');
   return {documentId:d.documentId,sourceUrl:d.sourceUrl,sourceType:'wiki',nodeToken:d.nodeToken,title:d.title};
  }finally{this.controllers.delete(id);this.changed();}})());
 }
 async refreshGroupMute(items,includeOlder,signal){
  if(!this.adapter.groupMuteStatus)return;
  const ids=new Set(items.filter(c=>c.chatMode==='group').map(c=>c.chatId));
  // Fill unused slots with previously discovered groups, so changing a quiet
  // group's preference is picked up without fetching its messages or history.
  if(includeOlder&&ids.size<100){
   const cached=this.db.prepare("SELECT chat_id FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatMode')='group' ORDER BY chat_id").all(this.activeKey);
   let cursor=this.muteCursor??0;
   for(let i=0;i<cached.length&&ids.size<100;i++)ids.add(cached[cursor++%cached.length].chat_id);
   this.muteCursor=cached.length?cursor%cached.length:0;
  }
  if(!ids.size)return;
  const result=await this.adapter.groupMuteStatus({chatIds:[...ids],signal});
  if(result?.ok&&result.identity==='user')return result.data;
  // Failure of this optional lookup must not stop collection or erase a mute.
 }
 async discover(p){
  this.requireIdentity();const mixed=p.chatType==='all'&&p.recent===true;
  if(p.recent!==undefined&&p.recent!==true||!mixed&&!['p2p','group'].includes(p.chatType)||(p.pageToken!==undefined&&(typeof p.pageToken!=='string'||p.pageToken.length>8192)))fail('validation','会话分页参数无效。');
  const c=new AbortController(),epoch=this.epoch,id='discovery:'+randomUUID();this.controllers.set(id,c);
  return this.track((async()=>{try{
   await this.assertCurrentBinding(c.signal);if(epoch!==this.epoch)fail('process','发现已取消。');
   if(!this.connection.scopeGranted.includes('im:chat:read'))fail('permission','平台尚未授予会话发现能力。');
   const r=await this.adapter.listChats({chatType:p.chatType,pageSize:p.recent&&!mixed?30:50,...(p.recent?{recent:true}:{}),...(p.pageToken?{pageToken:p.pageToken}:{}),signal:c.signal});
   if(epoch!==this.epoch||c.signal.aborted)fail('process','发现已取消。');if(!r?.ok||r.identity!=='user')fail(r?.kind??'protocol',safeError(r?.kind??'protocol').message);
   if(!Array.isArray(r.data?.items)||typeof r.data.hasMore!=='boolean'
     ||r.data.hasMore&&(typeof r.data.nextPageToken!=='string'||!r.data.nextPageToken||r.data.nextPageToken===p.pageToken||Buffer.byteLength(r.data.nextPageToken)>4096))fail('protocol','会话分页结果无效。');
   for(const chat of r.data.items){
    if(!/^oc_[A-Za-z0-9_-]+$/.test(chat.chatId??'')||!['p2p','group'].includes(chat.chatType)||(!mixed&&chat.chatType!==p.chatType)||typeof chat.chatMode!=='string')fail('protocol','会话类型无法核对。');
   }
   const muted=await this.refreshGroupMute(r.data.items,mixed&&!p.pageToken,c.signal);
   if(epoch!==this.epoch||c.signal.aborted)fail('process','发现已取消。');
   this.persistence.transaction(()=>{
    // A mixed baseline applies to both types, even when one had no results.
    const key=type=>'chatBaseline:'+this.activeKey+':'+type;
    const types=mixed?['p2p','group']:[p.chatType];
    const exists=this.db.prepare("SELECT 1 FROM discovered WHERE account_key=? AND json_extract(chat_json,'$.chatType')=? LIMIT 1");
    const baseline=new Set(types.filter(type=>this.persistence.get(key(type),false)||exists.get(this.activeKey,type)));
    const get=this.db.prepare('SELECT chat_json FROM discovered WHERE account_key=? AND chat_id=?');
    const save=this.db.prepare('INSERT INTO discovered VALUES (?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET chat_json=excluded.chat_json');
    for(const chat of r.data.items){
     const old=get.get(this.activeKey,chat.chatId);
     const record={...chat};
     delete record.activity;delete record.lastMessageAtMs;delete record.muted;
     if(old){
      const previous=JSON.parse(old.chat_json);
      record.activity=previous.activity;
      record.lastMessageAtMs=previous.lastMessageAtMs;
      if(chat.chatMode==='group')record.muted=previous.muted;
     }else if(baseline.has(chat.chatType)&&!p.pageToken&&supported(chat))record.activity={kind:'discovered',id:randomUUID(),atMs:this.now()};
     save.run(this.activeKey,chat.chatId,JSON.stringify(record));
    }
    if(muted?.size){
     const setMute=this.db.prepare("UPDATE discovered SET chat_json=json_set(chat_json,'$.muted',json(?)) WHERE account_key=? AND chat_id=? AND json_extract(chat_json,'$.chatMode')='group'");
     for(const [chatId,value] of muted)setMute.run(JSON.stringify(value),this.activeKey,chatId);
    }
    if(!p.pageToken)for(const type of types)this.persistence.set(key(type),true);
    if(this.agent.defaultPolicy(this.activeKey))this.agent.syncReadPolicies();
   });
   // The directory is keyed by ID. The page must retain Feishu's activity
   // order, including for chats already in the directory before this sync.
   this.changed();
   const snapshot=this.snapshot(),byId=new Map(snapshot.chats.map(chat=>[chat.chatId,chat]));
   const items=[...new Set(r.data.items.map(chat=>chat.chatId))].map(id=>byId.get(id));
   return{snapshot,page:{items,hasMore:r.data.hasMore,nextPageToken:r.data.nextPageToken}};
  }finally{this.controllers.delete(id);}})());
 }
 updateChat(p){
  this.requireIdentity();if(!/^oc_[A-Za-z0-9_-]+$/.test(p.chatId??'')||['selected','paused','marker'].some(k=>typeof p[k]!=='boolean')||!object(p.actions)||Object.keys(p.actions).some(k=>!ACTIONS.includes(k)||typeof p.actions[k]!=='boolean')||!['allowed','denied','revoked'].includes(p.decision)||(p.expiresAtMs!==null&&!integer(p.expiresAtMs,1)))fail('validation','会话许可设置无效。');
  const row=this.db.prepare('SELECT chat_json FROM discovered WHERE account_key=? AND chat_id=?').get(this.activeKey,p.chatId);if(!row||!supported(JSON.parse(row.chat_json)))fail('permission','不能选择未发现、未知类型或未支持的会话。');
  if(p.expiresAtMs!==null&&p.expiresAtMs<=this.now()){
   const previous=this.permission(p.chatId);
   // An elapsed deadline can be retained only while explicitly withdrawing the same stored permission.
   if(!previous||previous.expiresAtMs!==p.expiresAtMs||typeof previous.selected!=='boolean'||typeof previous.paused!=='boolean'||!object(previous.actions)||p.decision==='allowed'||p.selected&&!previous.selected||previous.paused&&!p.paused||ACTIONS.some(action=>p.actions[action]===true&&previous.actions[action]!==true))fail('validation','会话许可设置无效。');
  }
  if(p.readMode!==undefined&&!['inherit','off'].includes(p.readMode))fail('validation','读取设置无效。');
  const excluded=!p.selected||p.decision!=='allowed';
  if(p.processing!==undefined&&(excluded||!['off','inherit'].includes(p.processing)))fail('validation','处理设置无效。');
  const previous=this.permission(p.chatId);
  const mode=excluded?'inherit':p.readMode??(p.actions.read_context?'custom':previous?.selected===false?'inherit':'off');
  const {processing,...permission}=p;
  this.stop();const value={...permission,readMode:mode,actions:Object.fromEntries(ACTIONS.map(x=>[x,!excluded&&p.actions[x]===true&&(x!=='read_context'||mode==='custom')])),revision:this.revision,source:'user_settings',approvedAtMs:this.now()};
  this.persistence.transaction(()=>{
   this.db.prepare('INSERT INTO permissions VALUES (?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET permission_json=excluded.permission_json').run(this.activeKey,p.chatId,JSON.stringify(value));
   if(!value.actions.read_context)this.revokeAll(p.chatId);
   if(excluded){
    this.db.prepare("UPDATE discovered SET chat_json=json_remove(chat_json,'$.activity','$.lastMessageAtMs') WHERE account_key=? AND chat_id=?").run(this.activeKey,p.chatId);
    this.agent.excludeChat(p.chatId);
   }
   else this.agent.applyChatRules(p.chatId,processing);
  });
  this.changed();
  this.agent.kick();
 }
 validPermission(chatId){const p=this.permission(chatId);if(!p?.selected||p.paused||p.decision!=='allowed'||!p.actions.read_context||(p.expiresAtMs!==null&&p.expiresAtMs<=this.now()))fail('permission','此会话未获当前有效的读取许可。');return p;}
 startInbox(p){
  this.requireIdentity();
  if(p.confirm!==true||typeof p.drafts!=='boolean'||(p.drafts?!/^[a-f0-9]{64}$/.test(p.modelFingerprint??''):p.modelFingerprint!==null))fail('validation','请核对收信和起草范围。');
  if(this.sleeping||READ_SCOPES.some(scope=>!this.connection.scopeGranted.includes(scope)))fail('permission','请先恢复连接并补全读取权限。');
  if(p.drafts&&(!modelReady(this.modelMetadata)||this.modelMetadata.fingerprint!==p.modelFingerprint))fail('permission','模型未连接或已更换。');
  const start=this.now(),previous=this.globalRead();
  if(p.extendGrantId!==undefined){
   if(!stableId(p.extendGrantId)||p.drafts)fail('validation','只能延长已有收信。');
   if(!previous?.automatic||previous.grantId!==p.extendGrantId||!Number.isSafeInteger(previous.expiresAtMs)||previous.expiresAtMs<=start)
    fail('conflict','原收信已变更，请重新开启。');
   // Keep the activation cutoff, grant id, usage and checkpoints. Do not
   // extend an existing model policy or change the processing switch.
   const extended={...previous,expiresAtMs:null,maxWindowsPerChat:null,revision:this.revision};
   this.db.prepare("UPDATE grants SET grant_json=? WHERE grant_id=? AND account_key=? AND decision='allowed'").run(JSON.stringify(extended),previous.grantId,this.activeKey);
   this.changed();
   return;
  }
  if(readDeadline(previous)>start)fail('conflict','请先停止现有的全局读取。');
  const g={scope:'global',automatic:true,grantId:randomUUID(),chatIds:[],revision:this.revision,approvedAtMs:start,source:'user_settings',
   earliestReadSec:Math.floor(start/1000),expiresAtMs:null,maxWindowsPerChat:null,maxMessagesPerWindow:100,maxRequestsPerWindow:4,minIntervalMs:30000};
  const key=this.activeKey;
  const global=this.agent.defaultPolicy(key);
  if(p.drafts&&!this.agent.storage.get('enabled',false)&&this.agent.storage.policies(key).some(item=>!item.inherited&&item.enabled&&!item.revoked&&item.expiresAtMs>start))fail('permission','请先核对单独策略再启用代理。');
  this.stop();
  this.persistence.transaction(()=>{
   if(previous)this.db.prepare("UPDATE grants SET decision='revoked' WHERE grant_id=?").run(previous.grantId);
   this.db.prepare('INSERT INTO grants VALUES (?,?,?,?)').run(g.grantId,key,JSON.stringify(g),'allowed');
   if(global)this.agent.storage.set('defaultPolicy:'+key,null);
   if(p.drafts)this.agent.enableInboxDrafts(g);
   else this.agent.syncReadPolicies();
  });
  this.inbox.reset(g.grantId);
  this.changed();
  this.agent.kick();
 }
 createGrant(p){
  this.requireIdentity();
  const custom=p.scope==='chat',ids=p.chatIds;
  if(!Array.isArray(ids)||!(custom?ids.length===1:p.scope===undefined&&ids.length>=1&&ids.length<=50)||
   new Set(ids).size!==ids.length||!ids.every(x=>/^oc_[A-Za-z0-9_-]+$/.test(x))||
   !integer(p.earliestReadSec,1,Math.floor(this.now()/1000)-1)||!integer(p.expiresAtMs,this.now()+1,this.now()+30*86400000)||
   !integer(p.maxWindowsPerChat,1,1000)||!integer(p.maxMessagesPerWindow,1,1000)||!integer(p.maxRequestsPerWindow,1,100)||!integer(p.minIntervalMs,1000,86400000))fail('validation','请设置完整、有限的读取范围。');
  const chats=this.chats();
  for(const id of ids){
   const chat=chats.find(c=>c.chatId===id);
   if(!chat?.selected||!chat.selectable||chat.decision!=='allowed')fail('permission','读取范围包含未支持或已排除的会话。');
   if(!custom){this.validPermission(id);if(chat.readMode!=='custom')fail('permission','请单独设置读取范围。');}
  }
  const g={...p,grantId:randomUUID(),revision:this.revision,approvedAtMs:this.now(),source:'user_settings'};
  if(custom)this.stop();
  this.persistence.transaction(()=>{
   const previous=custom?this.grants(chats).find(x=>x.scope==='chat'&&x.decision==='allowed'&&x.chatIds.includes(ids[0])):null;
   if(custom){
    const chat=chats.find(c=>c.chatId===ids[0]);
    this.revokeAll(chat.chatId);
    const permission={chatId:chat.chatId,readMode:'custom',selected:true,decision:'allowed',paused:chat.paused,marker:chat.marker,
     actions:{...chat.actions,read_context:true},expiresAtMs:null,revision:this.revision,source:'user_settings',approvedAtMs:this.now()};
    this.db.prepare('INSERT INTO permissions VALUES (?,?,?) ON CONFLICT(account_key,chat_id) DO UPDATE SET permission_json=excluded.permission_json').run(this.activeKey,chat.chatId,JSON.stringify(permission));
   }
   this.db.prepare('INSERT INTO grants VALUES (?,?,?,?)').run(g.grantId,this.activeKey,JSON.stringify(g),'allowed');
   if(readDeadline(previous)>this.now())this.db.prepare('INSERT INTO usage SELECT ?,chat_id,windows_used,requests_used,last_started_ms FROM usage WHERE grant_id=?').run(g.grantId,previous.grantId);
   for(const id of ids)this.db.prepare('INSERT OR IGNORE INTO usage(grant_id,chat_id) VALUES (?,?)').run(g.grantId,id);
   this.agent.syncReadPolicies(custom?ids[0]:undefined);
  });
  this.changed();
  if(custom)this.agent.kick();
 }
 revokeAll(chatId){
  if(!this.activeKey)return;
  if(!chatId&&this.agent.defaultPolicy(this.activeKey)){
   this.agent.storage.set('defaultPolicy:'+this.activeKey,null);
   this.agent.syncReadPolicies();
  }
  for(const row of this.db.prepare("SELECT grant_id,grant_json FROM grants WHERE account_key=? AND decision='allowed'").all(this.activeKey)){
   const grant=JSON.parse(row.grant_json);
   if(chatId&&!grant.chatIds.includes(chatId))continue;
   if(chatId&&grant.chatIds.length>1){
    // Narrow just this grant's scope. Retain all usage rows and limits.
    grant.chatIds=grant.chatIds.filter(id=>id!==chatId);
    this.db.prepare('UPDATE grants SET grant_json=? WHERE grant_id=?').run(JSON.stringify(grant),row.grant_id);
   }else this.db.prepare("UPDATE grants SET decision='revoked' WHERE grant_id=?").run(row.grant_id);
  }
 }
 grantFor(grantId,chatId){
  this.requireIdentity();if(this.paused||this.sleeping)fail('permission','读取已暂停。');
  const row=this.db.prepare('SELECT * FROM grants WHERE grant_id=? AND account_key=?').get(grantId,this.activeKey);if(!row||row.decision!=='allowed')fail('permission','读取许可已撤销或不属于当前账号。');
  const g=JSON.parse(row.grant_json),chat=this.chats().find(x=>x.chatId===chatId);
  if(g.automatic&&g.collectionPaused)fail('permission','自动收集已暂停。');
  if(!chat?.selectable||!chat.selected||chat.paused||chat.decision!=='allowed'||!chat.actions.read_context)fail('permission','此会话未获当前有效的读取许可。');
  if(readDeadline(g)<=this.now()||(g.scope==='global'?chat.readMode!=='inherit':chat.readMode!=='custom'||!g.chatIds.includes(chatId)))fail('permission','读取许可已到期或不包含此会话。');
  const scope=chat.chatType==='p2p'?'im:message.p2p_msg:get_as_user':'im:message.group_msg:get_as_user';if(!this.connection.scopeGranted.includes(scope)||!this.connection.scopeGranted.includes('im:message'))fail('permission','平台尚未授予此类型的消息读取能力。');return g;
 }
 async readWindow(p){
  if(!stableId(p.grantId)||!/^oc_[A-Za-z0-9_-]+$/.test(p.chatId??''))fail('validation','读取目标无效。');
  const g=this.grantFor(p.grantId,p.chatId),key=this.activeKey,epoch=this.epoch,id=randomUUID();
  if([...this.controllers.keys()].some(x=>x.startsWith('read:')))fail('conflict','已有读取窗口进行中。');
  this.persistence.transaction(()=>{
   if(g.scope==='global')this.db.prepare('INSERT OR IGNORE INTO usage(grant_id,chat_id) VALUES (?,?)').run(g.grantId,p.chatId);
   const usage=this.db.prepare('SELECT * FROM usage WHERE grant_id=? AND chat_id=?').get(g.grantId,p.chatId);if(!usage||!hasReadWindow(g,usage.windows_used)||usage.last_started_ms!==null&&this.now()-usage.last_started_ms<g.minIntervalMs)fail('permission','窗口额度已耗尽或尚未达到最小间隔。');this.db.prepare('UPDATE usage SET windows_used=windows_used+1,last_started_ms=? WHERE grant_id=? AND chat_id=?').run(this.now(),g.grantId,p.chatId);this.db.prepare('INSERT INTO runs(run_id,grant_id,account_key,chat_id,status,started_ms) VALUES (?,?,?,?,?,?)').run(id,g.grantId,key,p.chatId,'running',this.now());});
  const controller=new AbortController();this.controllers.set('read:'+id,controller);this.changed();
  const task=(async()=>{
   let messageCount=0,requests=0;
   const stillAllowed=()=>{if(controller.signal.aborted||epoch!==this.epoch||key!==this.activeKey)fail('process','读取已取消。');this.grantFor(g.grantId,p.chatId);};
   try{
    await this.assertCurrentBinding(controller.signal);stillAllowed();const store=this.store(key),chat=this.chats().find(x=>x.chatId===p.chatId);
    if(!store.getChat(p.chatId))store.selectChat(chat,{historyStartSec:g.earliestReadSec});
    const original=store.getChat(p.chatId);if(!g.scope&&g.earliestReadSec<original.historyStartSec)fail('permission','已有基线不能自动扩展到更早历史，请另行规划明确的数据范围。');
    const effectiveHistory=Math.max(original.historyStartSec,g.earliestReadSec);
    // Automatic grants have an exact local start time. Establish an empty
    // baseline at that instant, not at the first successful network poll.
    if(g.automatic&&!original.baselineDone)store.commitWindow({chatId:p.chatId,messages:[],endTimeSec:effectiveHistory,baseline:true,summary:{baseline:true,requestCount:0,endTimeSec:effectiveHistory}});
    const facade={getChat:chatId=>{const c=store.getChat(chatId);return c?{...c,historyStartSec:effectiveHistory}:null;},listMessages:chatId=>store.listMessages(chatId),commitWindow:window=>{stillAllowed();return store.commitWindow(window);}};
    const adapter={listMessages:async args=>{
     stillAllowed();if(requests>=g.maxRequestsPerWindow)return{ok:false,kind:'permission',message:'Request allowance exhausted'};this.persistence.transaction(()=>{this.db.prepare('UPDATE usage SET requests_used=requests_used+1 WHERE grant_id=? AND chat_id=?').run(g.grantId,p.chatId);this.db.prepare('UPDATE runs SET requests=requests+1 WHERE run_id=?').run(id);requests++;});
     const remaining=g.maxMessagesPerWindow-messageCount;if(remaining<=0)return{ok:false,kind:'permission',message:'Message limit reached'};
     const result=await this.adapter.listMessages({...args,startTimeSec:Math.max(args.startTimeSec,effectiveHistory),pageSize:Math.min(args.pageSize,remaining)});
     if(result?.ok){if(!Array.isArray(result.data?.items))return{ok:false,kind:'protocol'};messageCount+=result.data.items.length;this.db.prepare('UPDATE runs SET messages=? WHERE run_id=?').run(messageCount,id);}stillAllowed();
     if(result?.ok&&(messageCount>g.maxMessagesPerWindow||result.data.hasMore&&messageCount>=g.maxMessagesPerWindow))return{ok:false,kind:'permission',message:'Incomplete bounded window'};
     if(g.automatic&&result?.ok)return {...result,data:{...result.data,items:result.data.items.filter(m=>m.createTimeMs>g.approvedAtMs)}};
     return result;
    }};
    const poller=new MessagePoller({adapter,store:facade,now:this.now,pageSize:Math.min(50,g.maxMessagesPerWindow),maxPages:g.maxRequestsPerWindow,maxRetries:1,baseBackoffMs:100,maxBackoffMs:1000});
    const result=await poller.syncChat(p.chatId,{endTimeSec:Math.floor(Math.min(this.now(),readDeadline(g))/1000),signal:controller.signal});
    if(!result.ok){this.db.prepare('UPDATE runs SET status=?,error_kind=?,completed_ms=? WHERE run_id=?').run(controller.signal.aborted?'cancelled':'failed',result.kind,this.now(),id);fail(result.kind,safeError(result.kind).message);}
    this.db.prepare("UPDATE runs SET status='complete',completed_ms=? WHERE run_id=?").run(this.now(),id);
    if(!result.data.baseline&&result.data.insertedMessageIds.length){
     const fresh=new Set(result.data.insertedMessageIds);
     const messages=store.listMessages(p.chatId);
     if(messages.some(m=>fresh.has(m.messageId)&&m.source==='self_unattributed'))this.agent.journal.collect(p.chatId,p.grantId,messages,fresh);
     const speech=messages.filter(m=>fresh.has(m.messageId)&&m.source!=='system'&&!m.deleted&&!m.bodyDeleted);
     if(speech.length){
      // Owner replies move an existing conversation without creating an alert.
      // An overlapping poll can insert an older message after a newer one.
      const latest=Math.max(...speech.map(m=>m.createTimeMs),chat.lastMessageAtMs??0);
      const peer=Math.max(...speech.filter(m=>m.source==='peer').map(m=>m.createTimeMs));
      const activity=peer>(chat.activity?.kind==='message'?chat.activity.atMs:0)
       ?{kind:'message',id:randomUUID(),atMs:peer}:chat.activity;
      this.db.prepare("UPDATE discovered SET chat_json=json_set(chat_json,'$.lastMessageAtMs',?,'$.activity',json(?)) WHERE account_key=? AND chat_id=?").run(latest,JSON.stringify(activity??null),key,p.chatId);
     }
    }
    // A no-change poll has no events to schedule. Startup and policy changes
    // independently rescan committed rows, including after a process interruption.
    if(result.data.insertedMessageIds.length&&this.agent.ingest(p.chatId)&&g.automatic)this.agent.kick();
   }catch(e){this.db.prepare("UPDATE runs SET status=?,completed_ms=?,error_kind=? WHERE run_id=? AND status='running'").run(controller.signal.aborted?'cancelled':'failed',this.now(),e.kind??'process',id);throw e;}
   finally{this.controllers.delete('read:'+id);this.changed();}
  })();await this.track(task);return this.snapshot();
 }
 deleteBodies(){
  for(const row of this.db.prepare('SELECT account_key FROM accounts').all()){
   const s=this.store(row.account_key);s.db.exec('PRAGMA secure_delete=ON');
   s.transaction(()=>{
    for(const m of s.db.prepare('SELECT message_id,message_json FROM messages WHERE account_key=?').all(s.accountKey)){const value=JSON.parse(m.message_json);if(typeof value.text==='string')value.contentSha256=hash(value.text);delete value.text;value.bodyDeleted=true;s.db.prepare('UPDATE messages SET message_json=? WHERE account_key=? AND message_id=?').run(JSON.stringify(value),s.accountKey,m.message_id);}
    for(const op of s.db.prepare('SELECT operation_id,operation_json FROM operations WHERE account_key=?').all(s.accountKey)){const value=JSON.parse(op.operation_json);if(typeof value.text==='string')value.contentSha256=hash(value.text);delete value.text;if(value.authorization){delete value.authorization.text;}value.bodyDeleted=true;s.db.prepare('UPDATE operations SET operation_json=?,last_result_json=NULL WHERE account_key=? AND operation_id=?').run(JSON.stringify(value),s.accountKey,op.operation_id);}
   });invalidateTraffic(s);s.db.exec('PRAGMA wal_checkpoint(TRUNCATE);VACUUM;');
  }
  this.db.exec("UPDATE discovered SET chat_json=json_remove(chat_json,'$.activity','$.lastMessageAtMs') WHERE json_extract(chat_json,'$.activity.kind')='message'");
  this.db.exec("UPDATE discovered SET chat_json=json_remove(chat_json,'$.lastMessageAtMs') WHERE json_extract(chat_json,'$.lastMessageAtMs') IS NOT NULL");
  this.agent.deleteBodies();this.agentTools.deleteBodies();
  this.persistence.checkpoint();
 }
 async clearConfiguration(erase){
  if(this.maintenance)fail('conflict','已有本机数据清理正在进行。');this.maintenance=true;try{
  this.stop();this.paused=true;this.persistence.set('paused',true);this.connection.identityState='unverified';this.connection.independentStorageAccepted=false;this.changed();await this.settle();this.revokeAll();
  this.agent.clearConfiguration(erase);this.agentTools.clearConfiguration(erase);
  this.db.exec("UPDATE grants SET decision='revoked';DELETE FROM permissions;DELETE FROM discovered;DELETE FROM settings WHERE key LIKE 'chatBaseline:%';");
  // Only our own profile is removed, after every child operation has settled.
  // Host/shared credentials and server-side authorizations are never touched.
  rmSync(this.feishuPaths.root,{recursive:true,force:true});if(this.externalProfile.state==='ready')for(const path of Object.values(this.feishuPaths))mkdirSync(path,{recursive:true,mode:0o700});
  this.profileInstance=randomUUID();this.persistence.set('externalProfileInstance',this.profileInstance);
  if(erase){this.configInstance=randomUUID();this.persistence.set('configInstance',this.configInstance);}
  this.adapter.configInstance=this.configInstance;
  this.connection={...defaultConnection(),profileInstance:this.profileInstance};this.connection.reason='Vesivo 自己的飞书登录、配置和本地许可已清除；平台授权未撤销。';
  this.persistence.set('activeKey',null);this.preferences={appearance:'system',defaultMarker:false};this.persistence.set('preferences',this.preferences);
  if(erase){
   // The worker's current directory is an owned node/cwd. Retain that empty
   // skeleton while removing every file below it; unlinking cwd would break it.
   if(existsSync(this.nodePaths.root))for(const name of readdirSync(this.nodePaths.root)){
    const path=join(this.nodePaths.root,name);
    if(Object.entries(this.nodePaths).some(([key,value])=>key!=='root'&&value===path)){
     for(const child of readdirSync(path))rmSync(join(path,child),{recursive:true,force:true});
    }else rmSync(path,{recursive:true,force:true});
   }
   for(const s of this.stores.values())s.close();this.stores.clear();
   for(const row of this.db.prepare('SELECT account_key FROM accounts').all()){const dir=join(this.dataDir,'accounts',row.account_key);for(const name of ['messages.sqlite','messages.sqlite-wal','messages.sqlite-shm','messages.sqlite.lock']){try{unlinkSync(join(dir,name));}catch(e){if(e.code!=='ENOENT')throw e;}}}
   this.db.exec('DELETE FROM accounts;DELETE FROM grants;DELETE FROM usage;DELETE FROM runs;DELETE FROM discovered;DELETE FROM permissions;');
   this.db.prepare("DELETE FROM settings WHERE key IN ('powerEvents','legacySharedConnection','legacySharedConfigInstance','preparationArchives')").run();
   this.connection.reason='本机消息、去重与执行账本已彻底清除。未来重新批准读取可能重新取得历史；未执行平台退出或撤权。';this.db.exec('PRAGMA wal_checkpoint(TRUNCATE);VACUUM;');
  }
  this.changed();
  }catch{this.connection.identityState='unverified';this.connection.independentStorageAccepted=false;this.connection.reason='Vesivo 本地清理未完成，活动已暂停。请检查本地目录访问权限后再处理；不会重新生成密钥或自动登录。';this.changed();fail('storage',this.connection.reason);}finally{this.maintenance=false;}
 }
 recordPowerEvent(event){const previous=this.persistence.get('powerEvents',{sleepCount:0,wakeCount:0});this.persistence.set('powerEvents',{sleepCount:previous.sleepCount+(event==='sleep'?1:0),wakeCount:previous.wakeCount+(event==='wake'?1:0),lastEvent:event,lastEventAtMs:this.now()});}
 async sleep(){this.stop();this.sleeping=true;this.recordPowerEvent('sleep');this.changed();await this.settle();}
 async wake(){this.sleeping=false;this.recordPowerEvent('wake');this.changed();this.agent.kick();/* Existing valid delegation only; no new grant. */}
 async shutdown(){if(this.closed||this.stopping)return;this.stopping=true;this.stop();await this.settle();await this.agent.close();for(const s of this.stores.values())s.close();this.stores.clear();this.persistence.close();this.closed=true;}
}
