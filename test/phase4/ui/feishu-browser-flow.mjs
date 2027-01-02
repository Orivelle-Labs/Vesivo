// Run after npm run build. Production Vue, ClientService, provisioning, CLI
// parsers and SQLite, with local substitutes for Tauri and Feishu only.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { chromium } from '@playwright/test';
import { legacyGrant, legacyPolicy } from '../../phase2/legacy-defaults.mjs';
import { ClientService } from '../../../src/client/service.mjs';
import { FeishuCli } from '../../../src/cli/adapter.js';
import { syntheticRuntimeEnvironment } from '../backend/owned-runtime-fixture.mjs';
import { deferred, syntheticScopes, syntheticMessage, ok } from '../../phase2/fixtures.mjs';
import { focusRecoveryFixture } from './focus-recovery-flow.mjs';
import { humanHandlingFixture } from './human-handling-flow.mjs';
import { optionalReplyFixture } from './optional-reply-flow.mjs';
import { memorySuggestionsFixture } from './memory-suggestions-flow.mjs';
import { topicFixture, checkTopicDirectory, checkMentionInbox } from './topic-directory-flow.mjs';

const scratch = resolve('.local/phase4-test');
mkdirSync(scratch, { recursive: true, mode: 0o700 });
const work = mkdtempSync(join(scratch, 'feishu-flow-'));
const dist = resolve('dist'), dataDir = join(work, 'data');
const config = join(dataDir, 'external/v1/feishu/config/config.json');
const appId = 'cli_fixtureApp', openId = 'ou_fixtureAccount';
const storage = new Map(), setup = deferred(), commands = [], pages = [], faults = [];
const output = (value, exitCode = 0) => ({ exitCode, stdout: JSON.stringify(value), stderr: '' });
const envelope = data => output({ ok: true, identity: 'user', data });
let scopes = [], login, registrations = 0, configured = 0, polls = 0;
let groupMuted = false, identityCheck, viewAttached = true;
async function runner({ args, input, signal }) {
  const key = args.slice(0, 3).join(' ');
  if (key === 'config init --app-id') {
    configured++;
    writeFileSync(config, JSON.stringify({ apps: [{ name: 'vesivo', appId, brand: 'feishu', users: [],
      appSecret: { source: 'keychain', id: 'appsecret:' + appId } }] }), { mode: 0o600 });
    return output({});
  }
  if (key === 'config set dpop') {
    const value = JSON.parse(readFileSync(config));
    value.apps[0].dpopMode = args[3]; writeFileSync(config, JSON.stringify(value));
    return output({});
  }
  if (key === 'auth login --no-wait') {
    login = deferred();
    return output({ device_code: 'synthetic-only', expires_in: 600,
      verification_url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=synthetic' });
  }
  if (key === 'auth login --device-code') {
    polls++;
    const current = login;
    signal.addEventListener('abort', () => current.resolve('cancel'), { once: true });
    const action = await current.promise;
    if (action === 'cancel') return { aborted: true };
    if (action === 'expire') return output({ event: 'authorization_failed', error: 'Device code expired, please try again' }, 3);
    const missing = action === 'partial' ? ['im:chat:read'] : [];
    scopes = [...syntheticScopes,'im:message.send_as_user'].filter(scope => !missing.includes(scope));
    return output({ event: 'authorization_complete', user_open_id: openId, granted: scopes, missing }, missing.length ? 3 : 0);
  }
  if (key === 'auth status --json') return output({
    appId, brand: 'feishu', tokenType: 'DPoP', dpopKeyStatus: 'available', dpopKeyProvider: 'software-file',
    dpopKeySecurityLevel: 'L3', identities: { user: { available: scopes.length > 0, openId, scope: scopes.join(' ') } },
  });
  if (key === 'api GET /open-apis/authen/v1/user_info') {
    if (identityCheck) await identityCheck.promise;
    return envelope({ open_id: openId, tenant_key: 'fixture', name: '模拟账号' });
  }
  if (key === 'api GET /open-apis/im/v1/chats') {
    const params = JSON.parse(args[args.indexOf('--params') + 1]);
    assert.equal(service.connection.identityState, 'verified');
    assert.equal(params.sort_type, 'ByActiveTimeDesc');
    assert.equal(params.page_size, 50);
    assert.equal(params.types, 'p2p,group');
    if (params.page_token === 'second') return envelope({ has_more: false, items: [
      { chat_id: 'oc_second', name: '李明', chat_mode: 'p2p', p2p_target_type: 'user', p2p_target_id: 'ou_second' },
    ] });
    return envelope({ has_more: true, page_token: 'second', items: [{ chat_id: 'oc_group', name: '产品讨论群', chat_mode: 'group' }, {
      chat_id: 'oc_fixture', name: '林悦', chat_mode: 'p2p', p2p_target_type: 'user', p2p_target_id: 'ou_peer',
    }] });
  }
  if (key === 'api POST /open-apis/im/v1/chat_user_setting/batch_get_mute_status') {
    assert.deepEqual(JSON.parse(input),{chat_ids:['oc_group']});
    return envelope({items:[{chat_id:'oc_group',is_muted:groupMuted}]});
  }
  faults.push('Unexpected CLI action: ' + key); throw Error('Unexpected CLI action');
}

const browser = await chromium.launchPersistentContext(join(work, 'profile'), {
  executablePath: process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: true, viewport: { width: 1248, height: 900 }, env: { ...process.env, TMPDIR: work },
  args: ['--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions', '--disable-breakpad'],
});
const page = browser.pages()[0];
page.setDefaultTimeout(7500);
page.setDefaultTimeout(5000);
page.on('pageerror', error => faults.push(error.message));
let events = Promise.resolve();
// The native shell supplies the public model summary alongside worker state.
const fixtureModel = { protocol: 'openai-responses', ready: true, keyConfigured: true, model: 'fixture', fingerprint: 'a'.repeat(64) };
// The historical JS service is sealed. Simulate the native display projection.
// Rust store tests cover persistence, account binding and pagination.
let handledRevision, handledDelay;
let reviewVersions;
let weeklySettings;
let organizationCase;
let memoryOrganization;
const closedTurns=new Map();
const withMarker=t=>{
  // The sealed JS service predates renewedAtMs on owner-requested drafts.
  if (t.ownerNote && ['queued','running'].includes(t.status)) t={...t,renewedAtMs:t.updatedAtMs};
  return closedTurns.has(t.taskId)?{...t,handledClosed:closedTurns.get(t.taskId)}:t;
};
const unread = new Map();
let showRichMessages = false, restoredCard = false, restoredQuote = false;
let heldIncoming = '';
// Keep the archived JS store as the old four-category fixture. Only its
// bridge translates rows. The registration, review and edit UI use native IPC.
function nativeMemory(row) {
  const category={knowledge:'knowledge',experience:'knowledge',habit:'preference',style:'preference'}[row.category];
  assert.ok(category);
  return {...row,category,...(row.kind?{kind:category==='knowledge'?'fact':'owner_preference'}:{})};
}
function archivedMemoryParams(params) {
  if (!('category' in params)) return params;
  assert.ok(['knowledge','preference'].includes(params.category));
  return {...params,category:params.category==='preference'?'habit':'knowledge'};
}
const nativeView = snapshot => {
  // The archived service predates the native verified capability projection.
  const connection={...snapshot.connection};
  if (connection.identityState==='verified')
    connection.grantedCapabilities=connection.scopeGranted.includes('im:message.send_as_user')?['reply']:[];
  const view={...snapshot,connection,model:fixtureModel,
    data:{...snapshot.data,...reviewVersions,bodyCount:snapshot.data.bodyCount+Number(showRichMessages && restoredCard)+Number(showRichMessages && restoredQuote)},
    agent:{...snapshot.agent,handledRevision,memoryOrganization,tasks:snapshot.agent.tasks.map(withMarker),
      learning:{...snapshot.agent.learning,...weeklySettings}},chats:snapshot.chats.map(c=>
    c.activity?.kind==='message' ? {...c,activity:{...c.activity,unreadCount:unread.get(c.activity.id)??1}} : c)};
  view.agent.memories=snapshot.agent.memories.map(nativeMemory);
  const overview=snapshot.agent.overview;
  if(overview)view.agent.overview={...overview,notes:overview.notes.map(nativeMemory)};
  organizationCase?.project(view);
  return view;
};
const messages = [], sends = [], modelRequests = [];
const draftDelay = deferred(), redraftDelay = deferred();
const deleteDelay = deferred();
let clock = Date.now();
const options = {
  now: () => clock,
  modelClient: {complete: async request => {
    modelRequests.push(request);
    if (modelRequests.length===9) await draftDelay.promise;
    if (modelRequests.length===10) await redraftDelay.promise;
    const result = [
      {role:'assistant',content:null,toolCalls:[{id:'draft-1',name:'messages_reply',arguments:{chatId:'oc_fixture',parentMessageId:null,text:'我们尽快核对。',sourceDocumentIds:[]}}]},
      {role:'assistant',content:'已核验'},
      {role:'assistant',content:JSON.stringify({style:'用短句，先交代判断。',experience:'先确认交付范围。'})},
      {role:'assistant',content:null,toolCalls:[{id:'draft-2',name:'messages_reply',arguments:{chatId:'oc_fixture',parentMessageId:null,text:'我将在今天完成。',sourceDocumentIds:[]}}]},
      {role:'assistant',content:JSON.stringify({notes:[
       {category:'style',text:'回答直接，给出下一步。',indices:[0],conflict:false},
       {category:'experience',text:'先核对依赖，再承诺时间。',indices:[0],conflict:false}
      ]})},
      {role:'assistant',content:null,toolCalls:[{id:'draft-inbox',name:'messages_reply',arguments:{chatId:'oc_group',parentMessageId:'om_auto',text:'可以，麻烦发一下链接。',sourceDocumentIds:[]}}]},
      {role:'assistant',content:JSON.stringify({notes:[{category:'style',text:'先给判断，再给时间。',indices:[0],conflict:false}]})},
      {role:'assistant',content:JSON.stringify({decision:'你希望安排哪一天？'})},
      {role:'assistant',content:'周三下午方便。'},
      {role:'assistant',content:'周三下午我有空。'},
      {role:'assistant',content:JSON.stringify({items:[{level:'urgent',status:'open',key:'INC-120',topic:'上线延期',title:'上线窗口待重新确认',
        summary:'验收未通过，发布时间可能调整。',reason:'需要发布负责人评估影响。',suggestion:'确认新的上线时间。',sources:['om_focus']}]})},
      {role:'assistant',content:'我先核实影响范围。'},
    ][modelRequests.length - 1];
    assert.ok(result);
    return {ok:true,callId:request.callId,modelFingerprint:request.modelFingerprint,message:result,usage:{promptTokens:100,completionTokens:20,totalTokens:120}};
  }},
  modelMetadata: fixtureModel, dataDir, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic/cli', runner,
  adapterFactory: args => Object.assign(new FeishuCli({ ...args, binaryPath: args.cliPath, runner }), {
    async listMessages({chatId}) {return ok({items:messages.filter(m=>m.chatId===chatId),hasMore:false});},
    async sendText({chatId,text}) {
      const message=syntheticMessage({chatId,text,id:'om_checked',atMs:clock,senderId:openId});
      sends.push(message);messages.push(message);return ok({message});
    },
    async getMessage({messageId}) {return ok({message:messages.find(m=>m.messageId===messageId)});}
  }),
  credentialStore: storage,
  registrationRequest: async form => {
    if (form.action === 'begin') {
      registrations++;
      return { device_code: 'fixture', user_code: 'fixture', expires_in: 120 };
    }
    assert.equal(form.action, 'poll');
    return setup.promise;
  },
  onState(snapshot) {
    if (!viewAttached) return;
    events = events.then(() => page.evaluate(s => globalThis.pushState(s), nativeView(snapshot)));
  },
};
let service = new ClientService(options);
const dialog = page.getByRole('dialog');
const button = name => page.getByRole('button', { name, exact: true });
const click = name => button(name).click();
const screenshot = async name => {
  await page.screenshot({ path: join(work, name + '.png'), animations: 'disabled' });
  assert.ok(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
};
async function until(condition) {
  for (let i = 0; i < 180; ++i) { if (condition()) return; await wait(20); }
  assert.fail(JSON.stringify({ commands, pages, polls, faults, status: service.connection.oauthState }));
}
async function restart() {
  await service.shutdown(); await events;
  viewAttached = false;
  service = new ClientService(options);
  const boot = await service.handle({ requestId: randomUUID(), method: 'runtime.startup', params: {} }, { internal: true });
  assert.equal(boot.ok, true);
  await page.goto('https://vesivo.test/');
  viewAttached = true;
}
try {
  await browser.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== 'https://vesivo.test' || !/^\/(assets\/[\w.-]+\.(js|css|svg|webp))?$/.test(url.pathname)) return route.abort();
    return route.fulfill({ path: join(dist, url.pathname === '/' ? 'index.html' : url.pathname) });
  });
  let conflictOnDiscovery = true, conflictOnLearning = true;
  const organizationDelay=deferred();
  const dismissDelay=deferred();
  const organizations=[];
  let conflictOnResume = false;
  let queuedDraft;
  let focusRecovery;
  let reactionReview;
  let conversationReview;
  let topicHistory;
  let reauthorizations=0;
  const reactionScope='im:message.reactions:read';
  const dismissals = [];
  const confirmations = [];
  const broadcastActions = [];
  const factAnswers = [];
  const replyChanges = [];
  let showingBroadcast = false;
  const deletions = [], scopeChanges = [];
  const ruleText='IR 漏洞需要供应商修复。';
  const legacyRule = {
    memoryId:'experience-0', category:'knowledge', kind:'fact', chatId:'oc_fixture', scope:'chat', allowedChatIds:['oc_fixture'],
    text:'规则　IR 漏洞\n'+ruleText, knowledgeType:'rule', verification:'verified', expiresAtMs:null,
    source:{type:'scheduled',messageIds:['om_legacy_rule']},
  };
  let rejectDeletion = false;
  let proposalReads = 0;
  const reviewTime = new Date(new Date().getFullYear(), 11, 21, 15, 42).getTime();
  const summaryTime = reviewTime + (6*60+18)*60000;
  const sourceReads = [];
  const transfers = [];
  const slowSource = deferred(), sourceReturned = deferred();
  let recap;
  const recapSaved=[], recapReads=[], summaryReads=[];
  const period={fromMs:reviewTime,toMs:reviewTime+179999};
  const transcript = ['分享文档前要核对<b>适用范围</b>。我习惯回复时先说结论，再列依据。','中午一起吃饭吗？','能帮我看一下文档吗？'].map((text,i)=>({
    text,messageId:['om_scope','om_unrelated','om_auto'][i],senderName:['我','林悦','周航'][i],
    createTimeMs:reviewTime+60_000*i,bytes:120,hash:String(i).repeat(64)
  }));
  await page.exposeFunction('callService', async request => {
    commands.push(request.method);
    if (request.method==='tasks.inbox' && request.params.taskId==='skip-current'
      && request.params.action==='dismiss') await dismissDelay.promise;
    // Synthetic display only. The native pipe tests bind the actual selected
    // texts, check the single-use model call, and persist the proposal.
    const local=data=>({requestId:request.requestId,ok:true,revision:service.revision,data});
    if (topicHistory && ['data.messages','data.topics','reading.mentions'].includes(request.method)) return local(topicHistory(request));
    if (reactionReview && ['snapshot','approvals.decide','tasks.inbox'].includes(request.method)) return local(reactionReview(request));
    const reviewData=conversationReview?.reply(request);
    if (reviewData!==undefined) return local(reviewData);
    // The archived JS service predates reactions. Project the native grant
    // without changing its saved scopes or opening a real authorization URL.
    if (request.method==='connection.authorizeTools' && request.params.capabilities.includes('reactions')) {
      assert.deepEqual(request.params,{capabilities:['reactions'],confirm:true});
      const granted=structuredClone(nativeView(service.snapshot()));
      granted.connection.scopeGranted.push(reactionScope);
      return local(granted);
    }
    const focusData=focusRecovery?.reply(request);
    if (focusData!==undefined) return local(focusData);
    // The archived service has no organizer. Project the native model job
    // separately from the archived service's reply and learning requests.
    if(organizationCase&&request.method==='memory.list'&&(!request.params.section||request.params.section==='proposals')){
      assert.equal(request.expectedRevision,undefined);
      return local(organizationCase.list(request.params));
    }
    if(request.method==='memory.organize'){
      assert.deepEqual(request.params,{modelFingerprint:fixtureModel.fingerprint,
        memoryVersion:organizationCase?'original':'organize-zero'});
      assert.equal(request.expectedRevision,service.revision);
      assert.ok(!memoryOrganization?.running);
      organizations.push(request);
      if(organizations.length===1)await organizationDelay.promise;
      service.bump();
      memoryOrganization={runId:randomUUID(),manual:true,
        ...(organizationCase?{running:true,currentBatch:1,batchCount:3}:{running:false,groups:0})};
      return local({...nativeView(service.snapshot()),memoryOrganization});
    }
    if(request.method==='memory.resolve'){
      assert.equal(request.expectedRevision,service.revision);
      const memoryResolution=organizationCase.resolve(request.params);
      service.bump();
      return local({...nativeView(service.snapshot()),memoryResolution});
    }
    // The archival worker cannot recheck. The original live approval
    // represents the new ID returned by the native recheck transaction.
    if (request.method==='approvals.decide' && request.params.approvalId==='timed-out-draft') {
      assert.deepEqual(request.params,{approvalId:'timed-out-draft',decision:'recheck'});
      return local(nativeView(service.snapshot()));
    }
    if (request.method==='agent.replies') replyChanges.push(request.params);
    if (request.method==='agent.focusSave') {
      assert.deepEqual(Object.keys(request.params).sort(),['chatId','instruction','link','modelFingerprint','notify','role','until']);
      assert.equal(request.params.modelFingerprint,fixtureModel.fingerprint);
      // Only the sealed JS test service still requires the retired fields.
      request={...request,params:{...request.params,keywords:[],confirm:true}};
    }
    // On an already-configured app the archived CLI fixture calls its
    // authorization-only path 'create'. Rust rejects a missing/replaced app.
    if(request.method==='connection.start' && request.params.mode==='reauthorize'){
      assert.equal(service.connection.configState,'ready');
      assert.deepEqual(request.params,{mode:'reauthorize'});
      reauthorizations++;
      request={...request,params:{mode:'create'}};
    }
    if(request.method==='data.messages' && request.params.summary){
      assert.equal(request.params.chatId,'oc_group');
      assert.equal(request.expectedRevision,undefined);
      const filter=request.params.summary;
      summaryReads.push(filter);
      if(filter.mode==='search') {
        assert.deepEqual(filter,{mode:'search',query:'文档 适用范围',...(filter.fromMs?period:{})});
        return local({chatId:'oc_group',modelFingerprint:fixtureModel.fingerprint,scope:'d'.repeat(64),
          grantId:service.globalRead().grantId,messages:[transcript[0]],total:1,maxBytes:18500});
      }
      if(filter.mode==='topic' && filter.anchorId==='om_scope') {
        return local({chatId:'oc_group',modelFingerprint:fixtureModel.fingerprint,scope:'d'.repeat(64),
          grantId:service.globalRead().grantId,messages:[transcript[0],transcript[2]],total:2,maxBytes:18500});
      }
      if(filter.mode==='range') assert.deepEqual(filter,{mode:'range',...period});
      else assert.equal(filter.mode,'topic');
      return local({chatId:'oc_group',modelFingerprint:fixtureModel.fingerprint,scope:'d'.repeat(64),
        grantId:service.globalRead().grantId,messages:transcript,total:3,maxBytes:18500});
    }
    if(request.method==='agent.learnNow' && request.params.selection){
      const p=request.params.selection;
      assert.deepEqual(Object.keys(p).sort(),['chatId','grantId','id','samples','scope']);
      assert.equal(p.chatId,'oc_group');
      assert.equal(p.grantId,service.globalRead().grantId);
      assert.equal(p.scope,'d'.repeat(64));
      assert.equal(request.params.modelFingerprint,fixtureModel.fingerprint);
      assert.deepEqual(p.samples,[0,2].map(i=>({id:transcript[i].messageId,hash:transcript[i].hash})));
      assert.ok(!JSON.stringify(p).includes('文档'));
      if(recapSaved.length===2){
        // A separate, explicit summary of the same text can yield no new proposals.
        service.bump();
        const view=nativeView(service.snapshot());
        view.agent.learning={...view.agent.learning,running:false,conversation:{id:p.id,chatId:p.chatId,
          status:'completed',reason:'已有相似记忆，或这段来源已被忽略或删除。',proposals:[]}};
        return local(view);
      }
      assert.equal(recap,undefined);
      const proposals=[
        {memoryId:'tmp-summary',category:'knowledge',indices:[0,1]},
        {memoryId:'tmp-pref',category:'preference',indices:[0]},
      ];
      recap=proposals.map(({memoryId,category,indices})=>({
        memoryId,category,scope:'chat',allowedChatIds:[p.chatId],pending:true,chatId:p.chatId,
        ...(category==='knowledge'?{knowledgeType:'rule',verification:'pending'}:{}),
        text:category==='knowledge'?'分享文档前核对适用范围。':'回复先说结论，再列依据。',
        source:{type:'conversation_summary',messageIds:indices.map(i=>p.samples[i].id)}
      }));
      reviewVersions={proposalVersion:'recap-0',memoryVersion:'summary-base'};
      service.bump();
      const view=nativeView(service.snapshot());
      view.agent.learning={...view.agent.learning,running:false,conversation:{id:p.id,chatId:p.chatId,status:'completed',proposals}};
      return local(view);
    }
    if(request.method==='memory.list' && request.params.section==='proposal'){
      const row=recap.find(item=>item.memoryId===request.params.memoryId);
      assert.ok(row);
      assert.ok(!recapSaved.some(item=>item.memoryId===row.memoryId));
      recapReads.push(row.memoryId);
      return local({...row,version:reviewVersions.proposalVersion});
    }
    if(request.method==='memory.manage' && recap?.some(item=>item.memoryId===request.params.memoryId)){
      assert.equal(request.expectedRevision,service.revision);
      assert.ok(!recapSaved.some(item=>item.memoryId===request.params.memoryId));
      recapSaved.push(request.params);
      reviewVersions=recapSaved.length===1?{proposalVersion:'recap-1',memoryVersion:'summary-1'}:undefined;
      service.bump();
      return local(nativeView(service.snapshot()));
    }
    // The historical JS service predates the native, read-only source view.
    // Rust tests cover resolution from real sample / operation records.
    if (request.method==='memory.list' && request.params.section==='source') {
      const {memoryId} = request.params;
      assert.deepEqual(request.params,{section:'source',memoryId});
      assert.equal(request.expectedRevision,undefined);
      sourceReads.push(memoryId);
      const note=service.agent.storage.proposals(service.activeKey).find(m=>m.memoryId===memoryId);
      const group=note?.chatId==='oc_group';
      const lines=[
        {sender:group?'周航':'林悦',text:group?'登录页白屏，大家能复现吗？':'今天能把测试包发给客户吗？',createTimeMs:reviewTime,truncated:false},
        {sender:'我',text:group?'发下机型、系统版本和操作录屏，我按相同环境试。':'支付回归还没跑完，我问下测试，下午四点前答复你。',createTimeMs:reviewTime+30000,truncated:false},
      ];
      if(memoryId==='p-1') {
        Object.assign(lines[0],{role:'提问',kind:'image'});
        Object.assign(lines[1],{role:'本人回复',kind:'message'});
        lines.push({sender:'周航',role:'反馈',kind:'message',text:'资料已补充，等待复测。',createTimeMs:reviewTime+40000,truncated:false});
      }
      if(memoryId==='p-3') {
        await slowSource.promise;
        sourceReturned.resolve();
      }
      const quoted=['p-0','p-1','p-3','p-102'].includes(memoryId);
      const data=note?{memoryId,chatId:note.chatId,updatedAtMs:note.updatedAtMs,
        ...(memoryId==='p-1'?{unavailableCount:1}:{}),
        messages:quoted?lines:[],reason:quoted?null:memoryId==='p-2'?'cleared':memoryId==='p-4'?'outcome':'unavailable'}:{};
      return {requestId:request.requestId,ok:true,revision:service.revision,data};
    }
    // The frozen fixture has no upgrade-only broadcast state. Assert the
    // exact user decision here. Native tests verify the resulting work.
    if (request.method==='tasks.inbox' && request.params.taskId==='broadcast-choice') {
      assert.equal(request.expectedRevision,service.revision);
      broadcastActions.push(request.params);
      return local(nativeView(service.snapshot()));
    }
    // Fact questions exist only in the native service. Capture the answer
    // without advancing the archived worker's unrelated scheduling question.
    if (request.method==='tasks.inbox' && request.params.taskId==='missing-fact') {
      assert.equal(request.expectedRevision,service.revision);
      factAnswers.push(request.params);
      return local(nativeView(service.snapshot()));
    }
    if (request.method==='tasks.inbox' && request.params.taskId==='quick-before-draft') {
      assert.deepEqual(request.params,{taskId:'quick-before-draft',version:7,action:'dismiss',note:''});
      return local(prepared);
    }
    // Exercise the native transfer request on the additional synthetic row.
    // Rust tests cover atomic creation, deduplication and approval revocation.
    if (request.method==='tasks.inbox' && request.params.action==='track') {
      transfers.push(request.params);
      assert.equal(request.params.taskId,'second-issue');
      assert.equal(request.expectedRevision, service.revision);
      return local(nativeView(service.snapshot()));
    }
    // The frozen JS fixture only knows the equivalent per-task close. The Rust
    // test independently checks the takeover receipt and untouched siblings.
    if (request.method==='tasks.inbox' && request.params.action==='takeover') {
      assert.ok(request.params.taskId && request.params.note==='');
      request.params.action='dismiss';
    }
    if (request.method==='tasks.handled') {
      const {action,changeId,chatId}=request.params;
      if (handledDelay) await handledDelay.promise;
      assert.equal(request.expectedRevision,service.revision);
      if(action==='undo') assert.equal(changeId,handledRevision);
      handledRevision=randomUUID();
      for(const t of service.agent.storage.tasks(service.activeKey)) {
        if(action==='undo') {
          if(closedTurns.get(t.taskId)===changeId) closedTurns.delete(t.taskId);
        } else if((!chatId||chatId===t.chatId)&&!closedTurns.has(t.taskId)&&!t.bodyDeleted&&/^(inbox|focus-reply):/.test(t.businessKey)
            &&(['completed','cancelled'].includes(t.status)||t.status==='paused'&&t.pauseSource==='takeover')) closedTurns.set(t.taskId,handledRevision);
      }
      service.bump();
      return {requestId:request.requestId,ok:true,revision:service.revision,data:nativeView(service.snapshot())};
    }
    if (request.method==='chats.markRead') {
      const {chatId,activityId}=request.params;
      const current=service.snapshot().chats.find(c=>c.chatId===chatId);
      assert.equal(current.activity.id,activityId);
      assert.equal(request.expectedRevision,service.revision);
      unread.set(activityId,0);
      service.bump();
      return {requestId:request.requestId,ok:true,revision:service.revision,data:nativeView(service.snapshot())};
    }
    if (showRichMessages && request.method==='reading.run') {
      const quote=request.params.restoreMessageId==='om_with_quote';
      assert.equal(quote?restoredQuote:restoredCard,false);
      assert.deepEqual(request.params,{chatId:'oc_fixture',grantId:service.globalRead().grantId,restoreMessageId:quote?'om_with_quote':'om_old_card'});
      assert.equal(request.expectedRevision,service.revision);
      if(quote) restoredQuote=true;
      else restoredCard=true;
      service.bump();
      return {requestId:request.requestId,ok:true,revision:service.revision,data:nativeView(service.snapshot())};
    }
    if (conflictOnDiscovery && request.method==='chats.discover' && request.params.chatType==='all') {
      conflictOnDiscovery=false;
      service.bump(); // A collector commit before the mixed page request.
    }
    if (conflictOnLearning && request.method==='agent.learning') {
      conflictOnLearning=false;
      service.bump(); // A read window completed while the consent dialog was open.
    }
    // Native Rust queues the picked turn in the same transaction as resume.
    // Only project that response here. The frozen JS service has no draft field.
    if (heldIncoming && request.method==='agent.takeover') {
      assert.equal(queuedDraft,undefined);
      assert.equal(request.expectedRevision,heldView.revision);
      assert.deepEqual(request.params,{chatId:'oc_fixture',takenOver:false,
        draft:{taskId:heldTask.taskId,version:heldTask.informationVersion}});
      queuedDraft=structuredClone(heldView);
      const task=queuedDraft.agent.tasks.find(t=>t.taskId===heldTask.taskId);
      Object.assign(task,{status:'queued',reason:null,ownerReview:undefined,renewedAtMs:clock,informationVersion:task.informationVersion+1});
      queuedDraft.agent.policies.find(p=>p.chatId===task.chatId).takenOver=false;
      queuedDraft.chats.find(c=>c.chatId===task.chatId).takenOver=false;
      return local(queuedDraft);
    }
    if (conflictOnResume && request.method==='agent.takeover' && !request.params.takenOver) {
      conflictOnResume=false;
      service.bump(); // Simulate a poll finishing just before the click is admitted.
    }
    // Weekly scheduling was coupled to the daily setting in the sealed JS
    // fixture. Check and project the two new fields. Rust tests run the jobs.
    let pendingWeekly;
    if(request.method==='agent.learning'){
      const {weekly,weeklyHour,...params}=request.params;
      assert.equal(typeof weekly,'boolean');
      assert.ok(Number.isInteger(weeklyHour)&&weeklyHour>=0&&weeklyHour<24);
      pendingWeekly={weekly,weeklyHour};
      request={...request,params};
    }
    // The sealed JS fixture can confirm only the original chat. Assert
    // the exact native scope before handing that equivalent action to it.
    if (request.method==='memory.manage' && request.params.action==='confirm') {
      if (reviewVersions) {
        confirmations.push(request);
        if (confirmations.length===1) service.bump(); // One unrelated commit before admission.
        else reviewVersions=undefined; // Resume the unversioned legacy fixture after this review.
      }
      const {scope,allowedChatIds,...params}=request.params;
      const note=service.agent.storage.proposals(service.activeKey).find(m=>m.memoryId===params.memoryId);
      assert.equal(scope,'chat');
      assert.deepEqual(allowedChatIds,[note.chatId]);
      request={...request,params:archivedMemoryParams(params)};
    }
    if (request.method==='memory.save') {
      const {scope,...params}=request.params;
      // The archived JS service only permits global preferences. Check the
      // native edit verbatim before projecting the new scope for the UI.
      if(scope==='global') {
        assert.equal(request.expectedRevision,service.revision);
        const {memoryId,chatId,category,text,expiresAtMs}=legacyRule;
        assert.deepEqual(params,{memoryId,chatId,category,text,expiresAtMs,allowedChatIds:[]});
        const original=service.agent.storage.memories(service.activeKey).find(m=>m.memoryId===memoryId);
        service.agent.storage.saveMemory({...original,scope,globalKnowledgeApproved:true});
        reviewVersions.memoryVersion='global-knowledge';
        service.bump();
        return local(nativeView(service.snapshot()));
      }
      assert.equal(scope,'chat');
      assert.equal(params.category,'knowledge');
      request={...request,params:archivedMemoryParams(params)};
    }
    if (request.method==='memory.manage' && request.params.action==='dismiss') {
      dismissals.push(request);
      if (dismissals.length===1) service.bump(); // Collection advanced, the suggestion did not.
    }
    // Check the version passed for a saved row before adapting it to the
    // archived service. Production Rust admission is exercised separately.
    if (request.method==='memory.manage' && ['enable','disable','global','chat'].includes(request.params.action)) {
      const {memoryVersion,...params}=request.params;
      scopeChanges.push(request);
      if (scopeChanges.length===1) service.bump();
      if (request.expectedRevision===service.revision) {
        assert.equal(memoryVersion,reviewVersions.memoryVersion);
        reviewVersions.memoryVersion='scope-'+scopeChanges.length;
      }
      request={...request,params};
    }
    if (request.method==='memory.delete') {
      deletions.push(request);
      if (deletions.length===1) {
        await deleteDelay.promise;
        service.bump(); // Inbox collection completed before the worker accepted the delete.
      }
      if (rejectDeletion) return {...local(null),ok:false,error:{kind:'storage',message:'fixture'}};
      if (request.expectedRevision===service.revision) reviewVersions.memoryVersion='removed-'+deletions.length;
    }
    // Add the simulated native rows before paging, including a one-row
    // refresh of a repaired quote outside the archived service's range.
    const richPage = showRichMessages && request.method==='data.messages' && request.params.chatId==='oc_fixture';
    const reply = await service.handle(richPage ?
      {...request,params:{...request.params,offset:0,limit:30}} : request);
    // The archived JS service predates the combined stop. Reflect the native
    // receipt here. Core tests check its transaction and restart behavior.
    if (reply.ok && request.method==='reading.pause' && request.params.paused) {
      await service.agent.handle('agent.configure',{enabled:false});
      reply.data=service.snapshot();
      reply.revision=service.revision;
    }
    if (showingBroadcast && reply.ok && request.method==='data.messages' && request.params.chatId==='oc_group') {
      for (const row of reply.data.messages) {
        if (row.messageId==='om_auto') Object.assign(row,{mentionsAll:true,mentionedMe:true});
      }
    }
    if (heldIncoming && request.method==='data.messages' && request.params.chatId==='oc_fixture' && reply.ok) {
      const latest=reply.data.messages[0];
      reply.data.messages=[
        {...latest,messageId:'om_mine',text:'我先核对一下。',source:'self_unattributed',createTimeMs:latest.createTimeMs+12000},
        {...latest,messageId:'om_held',text:heldIncoming,source:'peer'},
        {...latest,messageId:'om_tried',text:'飞书登录失败。',source:'peer',createTimeMs:latest.createTimeMs-60000},
      ];
      reply.data.total=3;
    }
    if(reply.ok && pendingWeekly)weeklySettings=pendingWeekly;
    if (request.method==='memory.list' && reply.ok && reply.data.memories) {
      reply.data.memories=reply.data.memories.map(nativeMemory);
    }
    if (request.method==='memory.list' && request.params.section==='proposals' && reply.ok) {
      proposalReads++;
      if (reviewVersions) reply.data.version=reviewVersions.proposalVersion;
    }
    if (request.method==='memory.list' && !request.params.section && reply.ok && reviewVersions) {
      reply.data.version=reviewVersions.memoryVersion;
    }
    if (richPage && reply.ok) {
      const first = reply.data.messages[0];
      reply.data.messages.push(
        {...first,messageId:'om_with_quote',parentId:'om_remote',text:'这个已经确认了。',quote:restoredQuote
          ?{source:'self_unattributed',msgType:'post',text:'请确认 **采购主体** <img src=x onerror="alert(1)">'}
          :{unavailable:true,canRestore:true}},
        {...first,messageId:'om_with_recall',text:'我再发一次。',quote:{msgType:'text',deleted:true}},
        {...first,messageId:'om_picture',msgType:'image',text:undefined,richText:undefined},
        {...first,messageId:'om_card',msgType:'interactive',text:undefined,
          richText:'<b>项目通知</b>\n@小宋 @我 **周五** 前确认\n【查看】',mentionedMe:true},
        {...first,messageId:'om_post',msgType:'post',text:undefined,richText:'<b>阶段<i>进展</i></b> 正常'},
        {...first,messageId:'om_escaped',text:'请在&lt;b&gt;周五&lt;/b&gt;之前确认<b>发布 ** 范围</b>。'},
        {...first,messageId:'om_markup',text:'__请核对__ <img src=x onerror="alert(1)">'},
        {...first,messageId:'om_old_card',msgType:'interactive',text:undefined,
          richText:restoredCard?'<b>补读成功</b>\n@林悦':undefined,canRestore:!restoredCard},
      );
      reply.data.total=reply.data.messages.length;
      const offset = request.params.offset ?? 0;
      reply.data.messages=reply.data.messages.slice(offset,offset+(request.params.limit ?? 30));
    }
    if (reply.ok && reply.data?.effect) {
      pages.push(new URL(reply.data.effect.openOfficialUrl).hostname);
      reply.data = reply.data.snapshot;
    }
    if (request.method==='tasks.list'&&reply.ok) reply.data.tasks=reply.data.tasks.map(withMarker);
    if (reply.ok && reply.data?.chats) reply.data = nativeView(reply.data);
    if (reply.ok && reply.data?.snapshot) reply.data.snapshot = nativeView(reply.data.snapshot);
    await events;
    return reply;
  });
  await page.addInitScript(() => {
    const handlers = [], listeners = {};
    globalThis.isTauri = true;
    globalThis.pushState = payload => listeners['vesivo://state']?.({ payload });
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback: fn => handlers.push(fn) - 1,
      invoke: async (cmd, args) => {
        if (cmd === 'plugin:event|listen') { listeners[args.event] = handlers[args.handler]; return args.handler; }
        if (cmd === 'plugin:event|unlisten') return;
        if (cmd === 'menubar_publish') { globalThis.menuSummary=args.summary; return; }
        if (cmd !== 'vesivo_call') throw Error('Unexpected IPC');
        return globalThis.callService(args.request);
      },
    };
  });
  await page.goto('https://vesivo.test/');
  await click('开始连接');
  await button('前往飞书授权').waitFor();
  assert.equal(await dialog.locator('input[type="checkbox"], .login-security').count(),0);
  assert.match(await dialog.innerText(),/继续即同意在本机独立保存飞书登录凭据/);
  await screenshot('start');
  await click('前往飞书授权');
  await until(() => pages.length === 1);
  assert.deepEqual(pages, ['open.feishu.cn']); assert.equal(polls, 0);
  setup.resolve({ client_id: appId, client_secret: 'synthetic-only' });
  await until(() => polls === 1);
  assert.deepEqual(pages, ['open.feishu.cn', 'accounts.feishu.cn']);
  await button('取消连接').waitFor();await screenshot('waiting');await click('取消连接');
  await until(() => service.connection.oauthState === 'cancelled'); await service.settle();
  // Reproduce the state left by the previous build's check of an absent login.
  await service.handle({ requestId: randomUUID(), method: 'connection.start', params: { mode: 'restore' }, expectedRevision: service.revision });
  assert.equal(service.connection.oauthState, 'needs_authorization');
  await restart(); await click('开始连接'); await dialog.waitFor(); await screenshot('saved-no-login');
  assert.deepEqual(await dialog.locator('button.btn.primary').allTextContents(), ['前往飞书授权']);
  assert.equal(await button('核对连接').count(), 0);
  const beforeDpop=commands.filter(c=>c==='connection.start').length;
  const authView=structuredClone(nativeView(service.snapshot()));
  for (const [dpopFailure,reason,action] of [
    ['saved','这台 Mac 上保存的登录未绑定 DPoP 密钥。请用原飞书账号重新授权。','重新授权飞书'],
    ['issuance','飞书本次只返回了普通登录凭据（Bearer），缺少设备绑定（DPoP）。已保留配置，请联系飞书支持核对本次签发。','知道了'],
  ]) {
    const view=structuredClone(authView);
    Object.assign(view.connection,{dpopFailure,reason});
    await page.evaluate(s=>globalThis.pushState(s),view);
    await button(action).waitFor();
    assert.equal(await dialog.getByRole('alert').innerText(),reason);
    assert.equal(await button('前往飞书授权').count(),0);
    await screenshot('dpop-'+dpopFailure);
  }
  assert.equal(await button('重新申请授权').count(),1);
  // A failed first login can reuse the configured app, even if an earlier
  // version had requested a strict grant. The worker owns the next policy.
  const retryView=structuredClone(authView);
  Object.assign(retryView.connection,{dpopFailure:'issuance',bearerRecovery:'single',dpopMode:'required',
    diagnosticId:randomUUID(),reason:'飞书仅返回普通凭据（Bearer）。'});
  await page.evaluate(s=>globalThis.pushState(s),retryView);
  await button('稍后再说').waitFor();
  assert.equal(await dialog.locator('.cbody h2').innerText(),'飞书授权未完成');
  assert.equal(await dialog.getByRole('alert').innerText(),'请重新授权以连接飞书。');
  assert.deepEqual(await dialog.locator('.cbody button').allInnerTexts(),['前往飞书授权','稍后再说']);
  assert.equal(await dialog.locator('details,input').count(),0);
  await screenshot('feishu-reauthorize');
  await click('稍后再说'); await dialog.waitFor({state:'hidden'});
  assert.equal(pages.length,2);
  await page.locator('.vs-connection').click(); await button('稍后再说').waitFor();
  assert.equal(commands.filter(c=>c==='connection.start').length,beforeDpop);
  await click('前往飞书授权'); await until(() => polls === 2);
  assert.equal(reauthorizations,1);
  assert.equal(service.connection.attemptId,authView.connection.attemptId);
  assert.deepEqual(pages,['open.feishu.cn','accounts.feishu.cn','accounts.feishu.cn']);
  login.resolve('expire');
  await dialog.getByText('授权已过期', { exact: true }).waitFor();
  await click('前往飞书授权'); await until(() => polls === 3); login.resolve('partial');
  await button('确认并连接').waitFor(); await screenshot('confirm');
  assert.equal(service.snapshot().connection.identityState, 'awaiting_confirmation');
  assert.equal(await dialog.locator('.vs-dialog-step').count(),0);
  assert.equal(await dialog.locator('.connect.confirm .portrait').count(),1);
  assert.equal(commands.includes('chats.discover'), false);
  await click('确认并连接'); await button('补充读取权限').waitFor();
  assert.equal(await button('查看会话').count(), 0);
  assert.equal(commands.includes('chats.discover'), false);
  await click('补充读取权限'); await until(() => polls === 4); login.resolve('grant');
  await button('查看会话').waitFor(); await screenshot('connected');
  assert.equal(service.snapshot().connection.readReady, true);
  const accountRows = dialog.locator('.account-rows .line');
  assert.equal(await accountRows.count(),3);
  assert.equal(await accountRows.filter({hasText:'授权详情'}).locator('em').innerText(),'DPoP');
  assert.equal(await dialog.getByRole('button',{name:/发送方式/}).count(),0);
  for (const label of ['收信授权','扩展权限','授权详情']) {
    await accountRows.filter({hasText:label}).click();
    assert.equal(await dialog.locator('.dlg-title h2').innerText(),label);
    if (label==='授权详情') {
      assert.equal(await dialog.locator('.pad .line').count(),3);
      assert.match(await dialog.innerText(),/当前授权到期.*续期凭据到期.*令牌类型/s);
      assert.doesNotMatch(await dialog.innerText(),/登录保护|绑定设备|设备密钥|available/);
      await screenshot('authorization-details');
    }
    await dialog.locator('.dlg-title').getByRole('button',{name:'返回'}).click();
    assert.equal(await dialog.locator('.dlg-title h2').innerText(),'飞书账号');
  }
  const syncCount = () => commands.filter(command => command === 'chats.discover').length;
  await until(() => syncCount() === 2 && service.snapshot().chats.length === 2);
  await events;
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  const missingReactions=structuredClone(nativeView(service.snapshot()));
  Object.assign(missingReactions.connection,{oauthState:'partial',scopeMissing:[reactionScope]});
  await page.evaluate(s=>globalThis.pushState(s),missingReactions);
  await click('补充表情回应权限');
  await button('前往飞书授权').waitFor();
  assert.match(await dialog.innerText(),/识别你在消息下的表情回应/);
  assert.doesNotMatch(await dialog.innerText(),/im:message|部分权限未获批/);
  assert.equal(await button('查看会话').isEnabled(),true);
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.equal(commands.includes('connection.authorizeTools'),false);
  await screenshot('reaction-permission');
  await click('前往飞书授权');
  await button('前往飞书授权').waitFor({state:'hidden'});
  assert.equal(commands.filter(c=>c==='connection.authorizeTools').length,1);
  assert.doesNotMatch(await dialog.innerText(),/表情回应/);
  assert.equal(await page.locator('.reaction-access').count(),0);
  await click('查看会话');
  assert.equal(polls, 4); assert.equal(registrations, 1); assert.equal(configured, 1);
  await page.getByRole('heading', { name: '会话', exact: true }).waitFor();
  assert.equal(await button('选择会话').count(), 0);
  assert.ok(service.snapshot().chats.every(c => c.selected));
  assert.equal(await page.getByText(/未同步完整|状态已变化/).count(),0);
  const chat = name => page.locator('.vc-rows .row').filter({ hasText: name });
  const contact = name => dialog.locator('.vs-chat-choice').filter({ hasText: name });
  const manage = async () => {assert.equal(await button('管理').count(),0);await click('会话设置');await dialog.getByText('会话管理',{exact:true}).waitFor();};
  const save = async () => {await click('保存');await dialog.waitFor({state:'hidden'});};
  const toggleExclusion = async (name, tab) => {
    await manage(); await click(tab); await contact(name).click(); await exclude.click(); await save();
  };
  assert.equal(await page.getByRole('link',{name:'收件箱'}).count(),0);
  assert.equal(await page.locator('.vs-nav-item').count(),5);
  assert.equal(await page.locator('.vs-sidebar [role=switch],.vs-sidebar .controls,.vs-sidebar .vc-state').count(),0);
  assert.equal(await page.locator('.vs-side-bottom a,.vs-side-bottom button').count(),2);
  const exclude = page.getByRole('switch', { name: '排除此会话' });
  await button('待处理').waitFor();
  assert.equal(await button('新动态').count(),0);
  const recentLabels = page.locator('.vc-rows .section-name').filter({ hasText:'最近活跃' });
  await chat('林悦').waitFor(); await chat('产品讨论群').waitFor();
  assert.deepEqual(await recentLabels.allTextContents(),['最近活跃2']);
  const displayedNames=()=>page.locator('.vc-rows .row-name').allTextContents();
  assert.deepEqual(await displayedNames(),['产品讨论群','林悦']);
  assert.equal(await page.locator('.vc-rows .row').count(),2);
  assert.equal(await page.locator('.vc-rows .row small').count(),0);
  assert.ok(service.snapshot().chats.every(c => !c.activity));
  assert.equal(await page.locator('.vs-nav-item').filter({hasText:'会话'}).locator('.vs-nav-count').count(),0);
  assert.equal(await chat('李明').count(),0);
  assert.equal(commands.includes('reading.run'), false);
  await page.screenshot({path:join(work, 'recent.png')});
  await manage();await click('联系人 1');await click('从飞书加载更多');
  await until(() => syncCount() === 3 && service.snapshot().chats.length === 3);
  await click('群聊 1'); await contact('产品讨论群').waitFor(); assert.equal(await contact('林悦').count(), 0);
  await screenshot('management');
  await exclude.click();assert.equal(service.snapshot().chats.find(c=>c.chatId==='oc_group').selected,true);
  await save(); assert.equal(service.snapshot().chats.find(c=>c.chatId==='oc_group').selected,false);
  await toggleExclusion('产品讨论群','已排除 1'); assert.ok(service.snapshot().chats.every(c=>c.selected));
  const search = page.getByRole('textbox', { name: '搜索联系人或群聊' });
  await click('待处理'); await chat('林悦').waitFor();
  assert.equal(await chat('李明').count(),0,'older pagination cannot replace the latest page');
  await search.fill('林悦'); await chat('林悦').waitFor();
  assert.equal(await chat('产品讨论群').count(), 0); await search.fill('');
  await manage();await click('联系人 2'); await contact('李明').waitFor(); await contact('林悦').click();
  assert.equal(await exclude.isChecked(), false);
  assert.equal(await dialog.getByRole('switch',{name:'显示代回复标识',exact:true}).count(),0);
  await exclude.click(); await save(); await manage();await button('已排除 1').waitFor();
  await click('刷新会话'); await until(() => syncCount() === 4);
  await click('已排除 1'); await contact('林悦').waitFor(); assert.equal(await contact('李明').count(), 0);
  const starts = () => commands.filter(command => command === 'connection.start').length;
  const beforeRestart = { starts: starts(), windows: pages.length };
  identityCheck = deferred();
  await restart();
  await button('正在自动登录…').waitFor();
  assert.ok(await button('正在自动登录…').isDisabled());
  assert.equal(await page.locator('.vs-connection-warning').count(),0);
  assert.equal(await dialog.count(), 0);
  assert.equal(syncCount(), 4);
  identityCheck.resolve(); identityCheck = null;
  await until(() => syncCount() === 5); await dialog.waitFor({state:'hidden'});
  assert.deepEqual({ starts: starts(), windows: pages.length }, beforeRestart);
  assert.equal(service.snapshot().connection.identityState, 'verified');
  await page.locator('.vs-nav-item').filter({hasText:'会话'}).click();
  await chat('产品讨论群').waitFor();
  assert.equal(await chat('林悦').count(),0,'exclusions also apply to the recent preview after restart');
  assert.equal(await chat('李明').count(),0);
  await manage();await click('已排除 1');await contact('林悦').click(); assert.equal(await exclude.isChecked(), true);
  assert.equal(await button('设置策略').count(), 0);
  assert.equal(await button('单独设置策略').count(), 0);
  await page.screenshot({ path: join(work, 'excluded.png') });
  await exclude.click();await save();await manage();await button('已排除 0').waitFor();
  await page.screenshot({ path: join(work, 'included.png') });
  assert.ok(service.snapshot().chats.every(c => c.selected && !c.actions.read_context));
  assert.equal(service.snapshot().readGrants.length, 0);
  assert.equal(service.snapshot().data.messageCount, 0);
  assert.equal(service.snapshot().runtime.paused, true);
  // A recorded login can disappear between launches. One failed restore must
  // surface authorization immediately, even with an old account alias.
  scopes = [];
  await restart(); await button('重新授权').waitFor();
  assert.deepEqual({ starts: starts(), windows: pages.length }, beforeRestart);
  assert.equal(await dialog.count(), 0);
  await click('重新授权'); await button('前往飞书授权').waitFor();
  assert.equal(await button('恢复登录').count(), 0); assert.equal(await button('重新连接').count(), 0); assert.equal(polls, 4);
  await click('前往飞书授权'); await until(() => polls === 5); login.resolve('grant');
  await button('查看会话').waitFor(); await until(() => syncCount() === 6);
  assert.ok(service.snapshot().chats.every(c => c.selected));
  assert.equal(registrations, 1); assert.equal(configured, 1);
  await click('查看会话');await toggleExclusion('产品讨论群','群聊 1');
  await manage();await button('已排除 1').waitFor();
  assert.equal(await button('全局规则').count(),0);
  await click('取消');await dialog.waitFor({state:'hidden'});
  // Upgrade a saved finite grant and full policy. The new UI cannot create these.
  const source='https://fixture.feishu.cn/docx/doc_fixture000';
  const legacy=legacyGrant(service,{scope:'global',chatIds:[],earliestReadSec:Math.floor(clock/1000)-600,expiresAtMs:clock+3600000,
    maxWindowsPerChat:8,maxMessagesPerWindow:100,maxRequestsPerWindow:4,minIntervalMs:1000});
  legacyPolicy(service,{enabled:true,modelConsent:true,readGrantId:legacy.grantId,expiresAtMs:legacy.expiresAtMs,actions:['reply','search_documents'],
    documentIds:['doc_fixture000'],documentSources:{doc_fixture000:source},disclosureDocumentIds:[],calendarId:null,attendeeIds:[]});
  await events;
  const reviewed = dialog.getByRole('checkbox',{name:/我已核对/});
  assert.deepEqual(new Set(service.grants()[0].chatIds),new Set(['oc_fixture','oc_second']));
  await manage();
  assert.equal(service.snapshot().agent.policies.length,2);
  assert.ok(service.snapshot().agent.policies.every(p=>p.inherited&&p.actions.includes('reply')));
  await click('已排除 1');await contact('产品讨论群').click();await exclude.click();await save();
  await manage();await button('已排除 0').waitFor();
  assert.equal(service.snapshot().agent.policies.filter(p=>!p.revoked).length,3);
  await click('联系人 2');await contact('林悦').click();await dialog.locator('summary').filter({hasText:'更多设置'}).click();
  const access=dialog.locator('.vc-advanced').getByText('跟随全局',{exact:true});
  assert.equal(await access.count(),2);
  await page.screenshot({path:join(work,'defaults.png')});
  await dialog.getByText(/代理停止起草和发送回复。记忆提炼、任务和学习按原设置继续/).waitFor();
  await click('由我回复');
  await button('恢复代理回复').waitFor();
  assert.equal(await button('由我回复').count(),0);
  assert.equal(service.snapshot().agent.policies.find(p=>p.chatId==='oc_fixture').takenOver,true);
  assert.ok(service.snapshot().agent.policies.filter(p=>p.chatId!=='oc_fixture').every(p=>!p.takenOver));
  await screenshot('owner-replies');
  await click('恢复代理回复');
  await button('由我回复').waitFor();
  assert.equal(service.snapshot().agent.policies.find(p=>p.chatId==='oc_fixture').takenOver,false);
  await click('单独设置读取'); await dialog.locator('#read-windows').fill('4');
  await dialog.getByRole('checkbox').check(); await click('保存单独读取');await dialog.locator('summary').filter({hasText:'更多设置'}).click();
  await button('恢复全局读取').waitFor();
  await click('单独设置策略');
  assert.equal(await dialog.locator('#policy-documents').inputValue(),source);
  await dialog.getByRole('checkbox',{name:'起草回复'}).uncheck();
  await reviewed.check();await click('保存会话策略');await dialog.locator('summary').filter({hasText:'更多设置'}).click();await button('恢复全局策略').waitFor();
  await contact('林悦').getByText('单独设置').waitFor();
  assert.equal(service.snapshot().agent.policies.filter(p=>!p.inherited).length,1);
  await page.screenshot({path:join(work,'custom.png')});
  await click('禁止读取');await page.getByText('已禁止',{exact:true}).waitFor();
  await click('恢复全局读取');await click('停用此会话策略');
  await page.getByText('已停用',{exact:true}).waitFor();
  await click('恢复全局策略');await contact('林悦').getByText('单独设置').waitFor({state:'hidden'});
  assert.equal(await access.count(),2);await click('取消');
  // Exercise the Vue controls down to the real send guard, using synthetic adapters only.
  assert.ok(!commands.includes('reading.run')&&!commands.includes('agent.configure'));
  assert.equal(service.snapshot().data.messageCount,0);
  const nav = name => page.locator('.vs-nav-item').filter({hasText:name}).click();
  const taskBadge = () => page.locator('.vs-nav-item').filter({hasText:'任务'}).locator('.vs-nav-count')
    .evaluate(el=>{const style=getComputedStyle(el);return [style.backgroundColor,style.color,style.borderRadius,style.lineHeight]});
  const inactive=await taskBadge();
  assert.notEqual(inactive[0],'rgba(0, 0, 0, 0)');
  await nav('任务');await page.getByText('暂无任务',{exact:true}).waitFor();
  assert.deepEqual(await taskBadge(),inactive);
  const emptyPanes=page.locator('.vt .board > :is(.left:has(.blank), .blank)');
  assert.equal(await emptyPanes.count(),2);
  for(const panel of await emptyPanes.all())assert.ok((await panel.boundingBox()).height>=270);
  await page.screenshot({path:join(work,'empty-tasks.png')});
  await nav('概览');await click('继续活动');
  const control = name => page.locator('.vo').getByRole('switch',{name,exact:true});
  const collector = control('自动收集'), agent = control('自主代理');
  assert.ok((await page.locator('.vo header h1').innerText()).replaceAll('\n','').startsWith(service.snapshot().connection.displayName+'，'));
  const scene = page.locator('.vo .scene');
  assert.ok(await scene.evaluate(el => getComputedStyle(el).maskImage.includes('linear-gradient')
    && el.getBoundingClientRect().bottom <= el.parentElement.getBoundingClientRect().bottom));
  await agent.click();
  const tick=async()=>{service.agent.kick();await service.agent.settle();await events;};
  await until(()=>service.snapshot().agent.enabled);
  for(let i=0;i<3;i++)await tick();
  assert.equal(modelRequests.length,0);
  clock+=3000;messages.push(syntheticMessage({id:'om_new',chatId:'oc_fixture',atMs:clock-1500,text:'预计什么时候交付？'}));
  for(let i=0;i<3;i++)await tick();
  unread.set(service.snapshot().chats.find(c=>c.chatId==='oc_fixture').activity.id,1);
  showRichMessages = true;
  service.changed();await events;
  await nav('会话');
  const activityBadge=page.locator('.vc-rows .unread-badge');
  const pendingBadge=button('待处理').locator('.vs-nav-count');
  assert.equal(await activityBadge.innerText(),'1');
  assert.equal(await pendingBadge.innerText(),'1');
  await click('待处理');
  await page.locator('.history').getByText('预计什么时候交付？',{exact:true}).waitFor();
  assert.equal(await chat('林悦').locator('.unread-badge').innerText(),'1');
  assert.equal(commands.includes('chats.markRead'),false,'automatic preview must not consume unread messages');
  const bubbles=page.locator('.history .bubble');
  await bubbles.filter({hasText:'[图片]'}).waitFor();
  const card=bubbles.filter({hasText:'项目通知'});
  assert.equal(await card.innerText(),'项目通知\n@小宋 @我 周五 前确认\n【查看】');
  assert.deepEqual(await card.locator('.at').allTextContents(),['@小宋','@我']);
  assert.deepEqual(await card.locator('strong').allTextContents(),['项目通知','周五']);
  assert.ok(await card.locator('strong').first().evaluate(el=>Number(getComputedStyle(el).fontWeight)>=700));
  assert.equal(await bubbles.locator('strong.italic').innerText(),'进展');
  const marked=bubbles.filter({hasText:'之前确认'});
  assert.equal(await marked.innerText(),'请在周五之前确认发布 ** 范围。');
  assert.deepEqual(await marked.locator('strong').allTextContents(),['周五','发布 ** 范围']);
  assert.equal(await bubbles.locator('img').count(),0);
  assert.equal(await bubbles.filter({hasText:'请核对'}).locator('strong').innerText(),'请核对');
  assert.equal(commands.includes('reading.run'),false,'no implicit history backfill');
  await bubbles.filter({hasText:'我再发一次'}).getByText('消息已撤回').waitFor();
  const quote=bubbles.filter({hasText:'这个已经确认了'}).locator('.message-quote');
  assert.equal(await quote.innerText(),'引用的原消息暂不可用');
  await button('从飞书补读引用').click();
  await quote.locator('strong').filter({hasText:'采购主体'}).waitFor();
  assert.equal(await quote.locator('b').innerText(),'我');
  assert.equal(await quote.locator('img').count(),0);
  await quote.scrollIntoViewIfNeeded();
  await page.screenshot({path:join(work,'quoted-message.png'),animations:'disabled'});
  assert.equal(await activityBadge.innerText(),'1');
  await button('从飞书补读正文').click();
  await bubbles.locator('strong').filter({hasText:'补读成功'}).waitFor();
  assert.equal(await page.locator('.restore-message').count(),0);
  assert.equal(await activityBadge.innerText(),'1','repair cannot consume the automatic preview');
  assert.equal(commands.filter(m=>m==='reading.run').length,2);
  await page.screenshot({path:join(work,'unread.png')});
  await page.setViewportSize({width:960,height:700});
  const crowded=nativeView(service.snapshot());
  crowded.chats.find(c=>c.chatId==='oc_fixture').activity.unreadCount=123;
  crowded.agent.focus.count=102;
  await page.evaluate(s=>globalThis.pushState(s),crowded);
  assert.equal(await activityBadge.innerText(),'99+');
  assert.equal(await chat('林悦').locator('.unread-badge').innerText(),'99+');
  assert.ok(await page.locator('.vc-list>.tabs').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  await page.screenshot({path:join(work,'unread-compact.png')});
  const visualReview=structuredClone(nativeView(service.snapshot()));
  const replyTask=visualReview.agent.approvals.find(a=>a.status==='pending' && a.toolName==='messages_reply').taskId;
  const waitingImages=structuredClone(visualReview);
  waitingImages.agent.approvals=waitingImages.agent.approvals.filter(a=>a.taskId!==replyTask);
  const imageTask=waitingImages.agent.tasks.find(t=>t.taskId===replyTask);
  Object.assign(imageTask,{status:'queued',imageSources:Array.from({length:6},(_,n)=>'om_picture_'+n),
    reason:'已读取 3/6 张图片，稍后自动继续。'});
  await page.evaluate(s=>globalThis.pushState(s),waitingImages);
  await page.locator('[role="status"]').filter({hasText:'已读取 3/6 张图片，稍后自动继续。'}).waitFor();
  assert.equal(await page.getByRole('button',{name:'重新起草'}).count(),0);
  assert.equal(sends.length,0);
  const allImages=structuredClone(visualReview);
  allImages.agent.tasks.find(t=>t.taskId===replyTask).imageSources=imageTask.imageSources;
  await page.evaluate(s=>globalThis.pushState(s),allImages);
  await page.getByText(/起草参考 6 张图片/).waitFor();
  assert.equal(await page.getByText(/已读取 3\/6 张图片/).count(),0);
  visualReview.agent.tasks.find(t=>t.taskId===replyTask).imageSources=['om_picture'];
  await page.evaluate(s=>globalThis.pushState(s),visualReview);
  await page.getByText(/起草参考 1 张图片/).waitFor();
  await page.screenshot({path:join(work,'picture-draft.png'),animations:'disabled'});
  await click('审阅回复');
  await dialog.getByText('已向模型提供 1 张图片，仅发送下方文字。').waitFor();
  await screenshot('picture-confirm');
  await click('稍后决定');
  await dialog.waitFor({state:'hidden'});
  assert.equal(sends.length,0);
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  assert.equal(await page.getByText(/起草参考 1 张图片/).count(),0);
  await page.setViewportSize({width:1248,height:900});
  const rowTop = await chat('林悦').evaluate(el=>el.offsetTop);
  await chat('林悦').click();
  await activityBadge.waitFor({state:'hidden'});
  await chat('林悦').locator('.unread-badge').waitFor({state:'detached'});
  assert.equal(await chat('林悦').locator('.unread-badge').count(),0);
  assert.deepEqual(await displayedNames(),['林悦'],'the currently opened row stays in place without a badge');
  assert.equal(await chat('林悦').evaluate(el=>el.offsetTop),rowTop);
  assert.equal(await chat('林悦').getAttribute('aria-pressed'),'true');
  assert.equal(await recentLabels.count(),0);
  await card.waitFor();
  // An older unread reminder with no local body must not be acknowledged by
  // the automatic preview or by navigating to an empty thread.
  const twoRows=nativeView(service.snapshot());
  // First verify independent turns stay selectable and use a single badge.
  const pending=twoRows.agent.tasks.find(t=>t.businessKey.startsWith('inbox:') && t.status==='waiting_owner');
  const sameChat=structuredClone(twoRows);
  sameChat.agent.tasks.push({...pending,taskId:'second-issue',businessKey:'inbox:second-issue',source:{type:'message',messageIds:['om_card']},
    incoming:'<b>第二个项目</b>',status:'waiting_owner',question:'另一个问题',
    suggestions:['先核对第二个项目的验收范围','等排期确认后再提供交付日期'],pendingCalls:[],updatedAtMs:pending.updatedAtMs-1});
  await page.evaluate(s=>globalThis.pushState(s),sameChat);
  const issues=page.getByRole('combobox',{name:'切换待处理事项'});
  await issues.waitFor();
  await page.locator('.history .msg.current').filter({hasText:'预计什么时候交付？'}).waitFor();
  const historyReads=()=>commands.filter(c=>c==='data.messages').length;
  const readsBeforeSwitch=historyReads();
  assert.equal(await page.locator('.vc-thread > .vc-issues').count(),0);
  assert.ok(await issues.evaluate(el=>!!el.closest('.dock .turn-card')));
  assert.ok(await button('上一项').isDisabled());
  await issues.click();
  const secondOption=page.getByRole('option').filter({hasText:'第二个项目'});
  assert.equal(await secondOption.locator('strong.message-run').innerText(),'第二个项目');
  assert.equal(await secondOption.locator('.issue-order').innerText(),'2');
  await issues.press('ArrowDown');
  await issues.press('Enter');
  await page.locator('.askbox').getByText('另一个问题').waitFor();
  assert.ok(await button('下一项').isDisabled());
  await page.locator('.history .msg.current').filter({hasText:'项目通知'}).waitFor();
  assert.equal(await issues.locator('.issue-number').textContent(),'2/2');
  assert.equal(await pendingBadge.innerText(),'1');
  assert.deepEqual(await displayedNames(),['林悦']);
  await click('上一项');
  await button('审阅回复').waitFor();
  await issues.click();
  await secondOption.click();
  const noteEditor=page.getByRole('textbox',{name:'补充信息'});
  // Sample the actual CSS transition at its midpoint, independently of the test runner's speed.
  async function changeNote(value,rows,animated=true) {
    const size=await noteEditor.evaluate((el,{value,rows})=>{
      const from=el.offsetHeight;
      el.value=value;
      el.dispatchEvent(new Event('input',{bubbles:true}));
      const motion=el.getAnimations().find(a=>a.transitionProperty==='height');
      let middle;
      if (motion) {
        motion.currentTime=motion.effect.getTiming().duration/2;
        middle=el.offsetHeight;
        motion.finish();
      }
      const css=getComputedStyle(el);
      const expected=Math.ceil(rows*parseFloat(css.lineHeight)+parseFloat(css.paddingTop)+parseFloat(css.paddingBottom));
      return {from,middle,to:el.offsetHeight,expected,overflow:css.overflowY,scrollable:el.scrollHeight>el.clientHeight+1};
    },{value,rows});
    assert.equal(size.to,size.expected,JSON.stringify(size));
    if (animated) assert.ok(size.middle>Math.min(size.from,size.to) && size.middle<Math.max(size.from,size.to),JSON.stringify(size));
    else assert.equal(size.middle,undefined);
    assert.equal(size.overflow,size.scrollable?'auto':'hidden');
    return size;
  }
  assert.ok(await button('先核对第二个项目的验收范围').isVisible());
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  const beforeChoice=commands.filter(c=>c==='tasks.inbox').length;
  await click('其他');
  assert.ok(await noteEditor.evaluate(el=>el===document.activeElement));
  assert.equal(await noteEditor.inputValue(),'');
  assert.ok(await button('起草回复').isDisabled());
  await noteEditor.fill('先核对验收范围，再决定是否排期');
  assert.ok(await button('起草回复').isEnabled());
  await click('其他');
  assert.equal(await noteEditor.count(),0);
  await click('其他');
  assert.equal(await noteEditor.inputValue(),'先核对验收范围，再决定是否排期');
  await click('上一项');
  await button('审阅回复').waitFor();
  await click('下一项');
  assert.equal(await noteEditor.inputValue(),'先核对验收范围，再决定是否排期');
  assert.equal(commands.filter(c=>c==='tasks.inbox').length,beforeChoice);
  assert.equal(historyReads(),readsBeforeSwitch,'selecting a locally visible turn keeps the original history');
  await click('转为任务');
  await click('取消');
  assert.equal(await noteEditor.inputValue(),'先核对验收范围，再决定是否排期');
  await noteEditor.clear();
  await click('转为任务');
  const trackName=page.getByRole('textbox',{name:'任务名称'});
  assert.equal(await trackName.inputValue(),'第二个项目');
  await trackName.fill('任'.repeat(81));
  assert.equal(await button('确认转为任务').isDisabled(),true);
  await trackName.fill('跟进第二个项目的验收');
  await page.screenshot({path:join(work,'transfer.png'),animations:'disabled'});
  await click('确认转为任务');
  await button('审阅回复').waitFor();
  assert.equal(await issues.count(),0);
  assert.deepEqual(transfers,[{taskId:'second-issue',version:pending.informationVersion,action:'track',note:'跟进第二个项目的验收'}]);
  assert.equal(sends.length,0);
  assert.equal(await pendingBadge.innerText(),'1');
  // Also exercise the reader's leave animation in a collection-only list.
  twoRows.agent.tasks=[];
  twoRows.agent.approvals=[];
  const second=twoRows.chats.find(c=>c.chatId==='oc_second');
  second.lastMessageAtMs=clock-60000;
  second.activity={id:'older',kind:'message',atMs:second.lastMessageAtMs,unreadCount:1,preview:'<b>稍后回复。</b>'};
  await page.evaluate(s=>globalThis.pushState(s),twoRows);
  await chat('李明').waitFor();
  assert.equal(await chat('李明').locator('.row-summary strong.message-run').innerText(),'稍后回复。');
  assert.deepEqual(await displayedNames(),['林悦','李明']);
  assert.equal(await pendingBadge.count(),0);
  await page.locator('.vc-items').evaluate(el=>{
    globalThis.rowMotion=[];
    el.addEventListener('animationstart',e=>{
      if(e.target.inert) globalThis.rowMotion.push('leave');
    });
    el.addEventListener('transitionrun',e=>{
      if(e.propertyName==='transform' && e.target.classList.contains('chosen')) globalThis.rowMotion.push('move');
    });
  });
  await chat('林悦').focus();
  await page.keyboard.press('ArrowDown');
  await chat('林悦').waitFor({state:'detached'});
  assert.deepEqual(await displayedNames(),['李明']);
  assert.equal(await chat('李明').evaluate(el=>el===document.activeElement),true);
  assert.equal(await page.locator('.vc-thread h2').innerText(),'李明');
  assert.equal(await activityBadge.innerText(),'1');
  await page.waitForFunction(()=>['move','leave'].every(k=>globalThis.rowMotion.includes(k)));
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await chat('李明').waitFor({state:'detached'});
  assert.deepEqual(await displayedNames(),['林悦'],'a read pending conversation must return with its approval');
  assert.equal(await chat('林悦').locator('.tag').innerText(),'待回复');
  await search.fill('林悦');await chat('林悦').waitFor();
  assert.equal(await chat('林悦').locator('.unread-badge').count(),0);
  await search.fill('');await chat('林悦').waitFor();
  showRichMessages = false;
  assert.equal(commands.filter(m=>m==='chats.markRead').length,1);
  assert.equal(await pendingBadge.innerText(),'1','reading must not resolve an approval');
  assert.equal(await recentLabels.count(),0,'confirmed activity takes precedence over the preview');
  assert.equal(await chat('产品讨论群').count(),0);
  assert.equal(await button('标为已看').count(),0);
  assert.equal(service.snapshot().chats.find(c=>c.chatId==='oc_fixture').activity.kind,'message');
  await nav('会话');await click('待处理');await click('审阅回复');
  assert.ok(await dialog.getByRole('button',{name:'仅放弃草稿',exact:true}).isEnabled());
  assert.ok(await button('确认发送').isDisabled());
  await dialog.getByText('预计什么时候交付？',{exact:true}).waitFor();
  await click('稍后决定');await click('审阅回复');
  assert.equal(sends.length,0);
  await reviewed.check();
  const draft = dialog.getByRole('textbox',{name:'最终发送正文'});
  await draft.fill('先定范围。');
  assert.ok(await button('确认发送').isDisabled());
  await reviewed.check();await screenshot('reply-confirmation');await click('确认发送');
  await until(()=>sends.length===1);await tick();
  assert.equal(sends[0].text,'先定范围。');
  assert.equal(service.snapshot().data.memoryCount,0);
  assert.equal(service.snapshot().data.proposalCount,2);
  await nav('设置');assert.doesNotMatch(await page.locator('.vs-settings').innerText(),/人工接管|操作账本/);
  assert.doesNotMatch(await page.locator('.vs-settings').innerText(),/消息发送记录|查看消息|默认显示代回复标识/);
  assert.equal(await page.getByRole('switch',{name:'显示代回复标识',exact:true}).count(),0);
  const ledger=await service.handle({requestId:randomUUID(),method:'data.operations',params:{offset:0,limit:20}});
  assert.equal(ledger.data.operations[0].status,'verified');
  const proposals=page.locator('.proposed');
  const memoryCard=label=>page.getByRole('region',{name:label,exact:true});
  const library=memoryCard('知识库'),preferences=memoryCard('个人偏好');
  const hiddenMetadata=/知识类型|验证状态|待验证|已执行|已验证|已失效|业务规则|操作流程/;
  const scopeDialog=page.getByRole('dialog',{name:'应用范围'});
  const picker=locator=>locator.getByRole('button',{name:/^应用范围，/});
  const chooseGlobal=async (locator,preview=false)=>{
    await picker(locator).click();
    await scopeDialog.getByText('全部会话',{exact:true}).click();
    if(preview){
      assert.deepEqual(await scopeDialog.locator('.scope-select b').allInnerTexts(),
        ['仅此会话','指定会话','全部会话','仅保存']);
      await page.screenshot({path:join(work,'knowledge-scope.png'),animations:'disabled'});
      assert.ok(await scopeDialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    }
    await scopeDialog.getByText('确定',{exact:true}).click();
    await scopeDialog.waitFor({state:'hidden'});
    assert.equal(await picker(locator).innerText(),'全部会话');
  };
  const badge=card=>card.locator('.review-toggle');
  const memorySearch=page.getByRole('searchbox',{name:'搜索记忆'});
  const dimensions=()=>page.locator('.memory .group').evaluateAll(cards=>cards.map(c=>[c.offsetTop,c.offsetHeight]));
  reviewVersions={proposalVersion:'pending-1',memoryVersion:'saved-1'};
  service.changed();await events;
  await nav('记忆');
  await badge(preferences).click();await page.getByText(/用短句，先交代判断/).waitFor();
  assert.equal(await page.locator('.memory .group').count(),2);
  assert.equal(await badge(library).locator('b').innerText(),'1');
  assert.equal(await badge(preferences).locator('b').innerText(),'1');
  assert.equal(await proposals.locator('.summarytitle b').innerText(),'个人偏好');
  await badge(library).click();
  const confirmMemory=proposals.filter({hasText:'先确认交付范围'}).getByRole('button',{name:'确认写入'});
  assert.equal(await picker(proposals).innerText(),'仅此会话');
  assert.doesNotMatch(await proposals.innerText(),hiddenMetadata);
  const readsBefore=proposalReads;
  await confirmMemory.evaluate(button=>{
    globalThis.reviewToggles=0;
    globalThis.reviewObserver=new MutationObserver(records=>globalThis.reviewToggles+=records.length);
    globalThis.reviewObserver.observe(button,{attributes:true,attributeFilter:['disabled']});
  });
  for(let i=0;i<8;i++){service.changed();await events;}
  assert.equal(await confirmMemory.evaluate(button=>{
    globalThis.reviewObserver.disconnect();
    return button.disabled || globalThis.reviewToggles>0;
  }),false);
  assert.equal(proposalReads,readsBefore);
  await confirmMemory.click();
  await until(()=>service.snapshot().data.memoryCount===1&&service.snapshot().data.proposalCount===1);
  assert.equal(confirmations.length,2);
  assert.deepEqual(confirmations[0].params,confirmations[1].params);
  assert.equal(confirmations[1].expectedRevision,confirmations[0].expectedRevision+1);
  assert.equal(await page.locator('.vs-error-banner').count(),0);
  const savedExperience=library.locator('.memrow').filter({hasText:'先确认交付范围'});
  await savedExperience.waitFor();
  assert.equal(await badge(library).count(),0);
  assert.equal(await savedExperience.locator('.memory-tag').count(),0);
  assert.doesNotMatch(await savedExperience.innerText(),/林悦|om_fixture/);
  assert.match(await savedExperience.innerText(),/1 个会话.*更新/);
  const sourceCount=sourceReads.length;
  await savedExperience.click();
  await dialog.getByRole('switch',{name:'启用记忆'}).waitFor();
  assert.equal(await dialog.locator('.memory-tag').innerText(),'知识库');
  assert.doesNotMatch(await dialog.innerText(),/查看来源|林悦|om_fixture|回复复盘|总结于/);
  await dialog.getByRole('button',{name:'1 个会话'}).click();
  await dialog.getByText('林悦',{exact:true}).waitFor();
  await dialog.getByRole('button',{name:'确认在全部会话中使用'}).waitFor();
  assert.equal(sourceReads.length,sourceCount);
  await screenshot('memory-detail');
  await dialog.getByRole('button',{name:'关闭'}).click();
  await dialog.waitFor({state:'hidden'});
  // Direct Feishu replies enter the journal without attributing them by hand.
  await click('配置');
  await dialog.getByRole('switch',{name:'回复学习'}).click();
  const imageLearning=dialog.getByRole('switch',{name:'图片学习'});
  assert.equal(await imageLearning.getAttribute('aria-checked'),'false');
  await imageLearning.click();
  assert.equal(await imageLearning.getAttribute('aria-checked'),'true');
  await imageLearning.click();
  await dialog.getByRole('switch',{name:'定期总结'}).click();
  await click('同意并开启');await dialog.waitFor({state:'hidden'});
  assert.equal(commands.filter(m=>m==='agent.learning').length,2,'a single click retries the interrupted save once');
  clock+=3000;messages.push(syntheticMessage({id:'om_next',chatId:'oc_fixture',atMs:clock-1500,text:'那具体何时能好？'}));
  for(let i=0;i<3;i++)await tick();
  await nav('会话');await click('待处理');await button('审阅回复').waitFor();
  assert.equal(modelRequests.length,4);
  assert.match(modelRequests[3].messages[1].content,/先确认交付范围/);
  assert.doesNotMatch(modelRequests[3].messages[1].content,/用短句，先交代判断/);
  clock+=3000;messages.push(syntheticMessage({id:'om_self',chatId:'oc_fixture',atMs:clock-1500,text:'我问下依赖方再答复。',senderId:openId}));
  for(let i=0;i<3;i++)await tick();
  assert.equal(sends.length,1);assert.equal(modelRequests.length,4);
  assert.equal(await button('审阅回复').count(),0);
  await nav('记忆');await page.getByRole('heading',{name:'1 条消息记录待总结'}).waitFor();
  assert.match(await page.locator('.learning').innerText(),/本次学习 1 条.*林悦/);
  assert.doesNotMatch(await page.locator('.memory').innerText(),/核对本人回复|确认是我|跳过复盘/);
  assert.ok(!commands.includes('tasks.review')&&!commands.includes('memory.samples'));
  assert.equal(modelRequests.length,4);
  await click('立即学习');await until(()=>service.snapshot().data.proposalCount===3);
  assert.equal(service.snapshot().agent.policies.find(p=>p.chatId==='oc_fixture').takenOver,true);
  assert.equal(service.snapshot().data.memoryCount,1);
  await page.getByRole('button',{name:'个人偏好待确认 2'}).waitFor();
  const baselineCards=await dimensions();
  assert.equal(new Set(baselineCards.map(c=>c[1])).size,1);
  await badge(preferences).click();
  await chooseGlobal(proposals);
  await click('下一条');
  assert.equal(await picker(proposals).innerText(),'仅此会话');
  assert.deepEqual(await dimensions(),baselineCards);
  assert.ok(await proposals.evaluate(el=>el.getBoundingClientRect().bottom<=document.querySelector('.vs-statusbar').getBoundingClientRect().top));
  await page.screenshot({path:join(work,'proposals.png'),animations:'disabled'});
  await proposals.filter({hasText:'回答直接'}).getByRole('button',{name:'编辑'}).click();
  await dialog.getByRole('combobox',{name:'记忆类型'}).click();
  assert.deepEqual(await dialog.getByRole('option').allInnerTexts(),['知识库','个人偏好']);
  await dialog.getByRole('option',{name:'知识库',exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  assert.doesNotMatch(await dialog.innerText(),hiddenMetadata);
  await chooseGlobal(dialog);
  await dialog.getByRole('combobox',{name:'记忆类型'}).click();
  await dialog.getByRole('option',{name:'个人偏好',exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  await picker(dialog).click();
  await scopeDialog.getByText('指定会话',{exact:true}).click();
  await scopeDialog.getByRole('textbox',{name:'搜索会话'}).waitFor();
  assert.equal(await scopeDialog.evaluate(el=>el.parentElement.closest('.vs-dialog')===null),true);
  await scopeDialog.getByText('仅保存',{exact:true}).click();
  await scopeDialog.getByText('取消',{exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  await dialog.getByRole('textbox',{name:'内容'}).fill('给出下一步。');
  await dialog.getByRole('button',{name:'确认写入'}).click();
  await dialog.waitFor({state:'hidden'});
  await page.getByRole('button',{name:'个人偏好待确认 1'}).waitFor();
  await proposals.getByText(/用短句，先交代判断/).waitFor();
  await click('返回记忆');
  await preferences.locator('.memrow').filter({hasText:'给出下一步。'}).waitFor();
  assert.ok(nativeView(service.snapshot()).agent.memories.some(m=>m.category==='preference'&&m.text==='给出下一步。'));
  for(const count of [1,0]){
    const card=count===1?preferences:library;
    await badge(card).click();
    await card.getByRole('button',{name:'忽略'}).click();
    await badge(card).waitFor({state:'hidden'});
    await until(()=>service.snapshot().data.proposalCount===count);
    assert.equal(await page.getByText('状态已变化，请核对后重试。').count(),0);
  }
  assert.equal(dismissals.length,3);
  assert.deepEqual(dismissals[1].params,dismissals[0].params);
  assert.notEqual(dismissals[1].requestId,dismissals[0].requestId);
  assert.equal(dismissals[1].expectedRevision,dismissals[0].expectedRevision+1);
  assert.equal(service.snapshot().data.memoryCount,2);
  assert.equal(sends.length,1);assert.match(modelRequests[4].messages[1].content,/我问下依赖方再答复/);
  await click('配置');
  await dialog.getByRole('switch',{name:'定期总结'}).click();
  await dialog.getByRole('switch',{name:'回复学习'}).click();
  await dialog.getByRole('button',{name:'保存',exact:true}).click();await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.learning.enabled,false);
  await nav('会话');await click('待处理');await chat('林悦').click();
  const previousHandoffs=commands.filter(m=>m==='agent.takeover').length;
  conflictOnResume=true;
  await click('恢复代理回复');await until(()=>!service.snapshot().agent.policies.find(p=>p.chatId==='oc_fixture').takenOver);
  assert.equal(commands.filter(m=>m==='agent.takeover').length,previousHandoffs+2);
  assert.equal(await page.getByText('状态已变化，请核对后重试。').count(),0);
  assert.equal(modelRequests.length,5);assert.equal(sends.length,1);
  await nav('设置');assert.equal(await page.getByRole('switch',{name:'启用自主代理'}).count(),0);
  assert.equal(await page.getByText('全局规则').count(),0);
  await page.getByRole('heading',{name:'数据',exact:true}).waitFor();
  assert.doesNotMatch(await page.locator('.vs-settings').innerText(),/默认预算|关于 Vesivo|使用与恢复|后台运行|平台连接|退出 Vesivo/);
  await page.screenshot({path:join(work,'settings.png')});
  await nav('概览');await agent.click();
  await until(()=>!service.snapshot().agent.enabled);
  assert.equal(await button('全部停止').count(),0);
  const revokeInbox=async()=>{
    await page.locator('.vs-side-bottom .vc-self').click();
    await dialog.getByRole('button',{name:/收信授权/}).click();
    await click('撤销收信');await click('确认撤销');
    await until(()=>!service.globalRead());await dialog.getByRole('button',{name:'关闭'}).click();await dialog.waitFor({state:'hidden'});
  };
  await revokeInbox();
  assert.equal(service.snapshot().agent.defaultPolicy,null);
  assert.equal(service.snapshot().readGrants.filter(g=>g.decision==='allowed').length,0);
  assert.equal(sends.length,1);
  assert.equal(modelRequests.length,5);
  // No manual kicks or read commands: the owned worker must handle an old
  // group's first new message even with the conversations page closed.
  groupMuted=true;
  await collector.click();
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.equal(await dialog.getByRole('switch').count(),0);
  await screenshot('inbox-consent');await click('开启收信');await dialog.waitFor({state:'hidden'});
  assert.equal(service.globalRead().expiresAtMs,null);assert.ok(service.globalRead().automatic);
  assert.equal(service.snapshot().agent.enabled,false);assert.equal(service.snapshot().agent.defaultPolicy,null);
  const grantId=service.globalRead().grantId;
  await agent.click();await click('开启自主代理');await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.defaultPolicy.draftOnly,true);
  assert.equal(service.globalRead().grantId,grantId);
  clock+=3000;messages.push({...syntheticMessage({id:'om_auto',chatId:'oc_group',atMs:clock-1200,text:'能帮我看一下文档吗？'}),mentionOpenIds:[openId]});
  await page.locator('.vo .proposal').waitFor({timeout:12000});
  assert.equal(await collector.isChecked(),true);assert.equal(await agent.isChecked(),true);
  assert.equal(await page.locator('.vo .trigger .at').innerText(),'@我');
  const groupNotice=structuredClone(nativeView(service.snapshot()));
  const notice=groupNotice.agent.tasks.find(t=>t.source.messageIds.includes('om_auto'));
  notice.mentionsAll=true;
  await page.evaluate(s=>globalThis.pushState(s),groupNotice);
  assert.deepEqual(await page.locator('.vo .trigger .at').allInnerTexts(),['@所有人']);
  viewAttached=false;
  const staged=structuredClone(groupNotice);
  for (let i=1;i<=3;i++) {
    const chatId='oc_switch_'+i, taskId='switch-'+i;
    staged.chats.push({...staged.chats.find(c=>c.chatId===notice.chatId),chatId,name:'会话 '+i});
    staged.agent.tasks.push({...notice,taskId,chatId,businessKey:'inbox:'+taskId,ownerReview:'skip',pendingCalls:[],
      source:{type:'message',messageIds:['om_switch_'+i]},incoming:'通知 '+i,updatedAtMs:notice.updatedAtMs-i});
  }
  await page.evaluate(s=>globalThis.pushState(s),staged);
  const inbox=page.locator('.vo .inbox');
  assert.equal(await inbox.locator('h2 span').innerText(),'4');
  const switchRow=async index=>inbox.evaluate(async(root,index)=>{
    const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
    root.querySelectorAll('.trigger')[index].click();
    await frame();
    const leaving=root.querySelector('.vo-fold-leave-active');
    const inert=!!leaving?.inert;
    // Vue applies the enter/leave targets on the second frame after its DOM patch.
    await frame();
    await frame();
    const animations=root.getAnimations({subtree:true}).filter(a=>a.transitionProperty);
    const properties=animations.map(a=>a.transitionProperty);
    await Promise.all(animations.map(a=>a.finished.catch(()=>{})));
    await frame();
    return {properties,inert};
  },index);
  await page.emulateMedia({reducedMotion:'no-preference'});
  const motion=await switchRow(1);
  assert.ok(motion.inert);
  assert.ok(motion.properties.includes('opacity') && motion.properties.includes('flex-grow'),JSON.stringify(motion));
  assert.equal(await inbox.getByRole('button',{name:'确认无需回复'}).count(),1);
  await inbox.evaluate(async root=>{
    for (const i of [2,3,0,1,3]) {
      root.querySelectorAll('.trigger')[i].click();
      await new Promise(resolve=>requestAnimationFrame(resolve));
    }
  });
  await inbox.locator('.vo-fold-leave-active').first().waitFor({state:'detached'});
  assert.equal(await inbox.locator('.proposal').count(),1);
  assert.equal(await inbox.locator('.trigger[aria-expanded=true] .summary').innerText(),'通知 3');
  await page.setViewportSize({width:960,height:700});
  await page.emulateMedia({reducedMotion:'reduce'});
  const still=await switchRow(0);
  assert.deepEqual(still.properties,[]);
  assert.equal(await inbox.locator('.proposal').count(),1);
  assert.ok(await inbox.evaluate(root=>{
    const card=root.getBoundingClientRect();
    // The trigger extends 9px into the card's padding on each side.
    return [...root.querySelectorAll('.con,.proposal,.trigger,.proposal button,.proposal p')].every(el=>{
      const box=el.getBoundingClientRect();
      return box.left>=card.left && box.right<=card.right && box.top>=card.top && box.bottom<=card.bottom
        && (el.matches('.con') || el.scrollWidth<=el.clientWidth+1 && el.scrollHeight<=el.clientHeight+1);
    });
  }));
  await inbox.screenshot({path:join(work,'overview-switch.png'),animations:'disabled'});
  await page.setViewportSize({width:1248,height:900});
  await page.emulateMedia({reducedMotion:'no-preference'});

  const timed=structuredClone(groupNotice);
  const review=timed.agent.approvals.find(a=>a.taskId===notice.taskId && a.status==='pending');
  review.approvalId='timed-out-draft';
  await page.evaluate(s=>globalThis.pushState(s),timed);
  await click('审阅回复');
  const editedText='先核对原稿，不要重新生成。';
  const textBox=dialog.getByRole('textbox',{name:'回复草稿'});
  await textBox.fill(editedText);
  const learnEdit=dialog.getByRole('checkbox',{name:'核验后复盘修改稿'});
  await learnEdit.uncheck();
  Object.assign(review,{status:'expired',canRecheck:true,expiresAtMs:Date.now()-1000});
  await page.evaluate(s=>globalThis.pushState(s),timed);
  await dialog.getByText('已保留草稿，发送前请重新核对。').waitFor();
  assert.ok((await dialog.locator('.vc-review').innerText()).startsWith(editedText));
  assert.equal(await dialog.getByRole('button',{name:'确认发送'}).count(),0);
  assert.equal(await inbox.locator('h2 span').innerText(),'1');
  await screenshot('held-draft');
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(await inbox.locator('.proposal p').innerText(),editedText);
  await click('核对草稿');
  await click('重新核对');
  await textBox.waitFor();
  assert.equal(await textBox.inputValue(),editedText);
  assert.equal(await learnEdit.isChecked(),false);
  assert.equal(await dialog.getByRole('button',{name:'确认发送'}).count(),1);
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(modelRequests.length,6);
  assert.equal(sends.length,1);
  // An existing login still needs an identity check. Keep the expired
  // approval visible, separate from a fifth chat that is only unread.
  const reconnect=structuredClone(staged);
  reconnect.agent.approvals=timed.agent.approvals;
  Object.assign(reconnect.connection,{identityState:'unverified',oauthState:'complete',readReady:false});
  reconnect.chats=reconnect.chats.filter(c=>c.chatId===notice.chatId || c.chatId.startsWith('oc_switch_'));
  reconnect.chats.push({...reconnect.chats[0],chatId:'oc_unread',name:'项目交流',muted:false,
    activity:{kind:'message',id:'om_unread',atMs:clock,preview:'文档已更新',unreadCount:1}});
  // The overview has the same copy for a deliberate disconnect and a lost login.
  const connectionColors=()=>page.evaluate(()=>['.vo .digest','.vs-connection small']
    .map(selector=>getComputedStyle(document.querySelector(selector)).color));
  const normalColors=await connectionColors();
  const stopped=structuredClone(reconnect);
  stopped.connection.oauthState='disconnected';
  await page.evaluate(s=>globalThis.pushState(s),stopped);
  assert.equal(await page.locator('.vo .digest').innerText(),'连接飞书后查看会话和任务。');
  assert.deepEqual(await connectionColors(),normalColors);
  await page.evaluate(s=>globalThis.pushState(s),reconnect);
  const [noteColor,accountColor]=await connectionColors();
  assert.equal(noteColor,accountColor);
  assert.notEqual(noteColor,normalColors[0]);
  assert.notEqual(accountColor,normalColors[1]);
  await page.screenshot({path:join(work,'overview-reconnect.png'),animations:'disabled'});
  await page.emulateMedia({colorScheme:'dark'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='dark');
  const [darkNote,darkAccount]=await connectionColors();
  assert.equal(darkNote,darkAccount);
  assert.notEqual(darkNote,noteColor);
  await page.screenshot({path:join(work,'overview-reconnect-dark.png'),animations:'disabled'});
  await page.emulateMedia({colorScheme:'light'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='light');
  await nav('会话');
  await button('重新连接飞书').waitFor();
  assert.equal(await button('待处理').locator('.vs-nav-count').innerText(),'4');
  const pendingGroup=page.getByRole('group',{name:'待处理会话 4',exact:true});
  assert.equal(await pendingGroup.locator('.row').count(),4);
  assert.doesNotMatch(await page.locator('.vc-rows').innerText(),/待处理会话/);
  const unreadGroup=page.locator('.vc-rows .section-name.fold');
  assert.equal(await unreadGroup.textContent(),'其他未读与新会话1');
  assert.equal(await unreadGroup.getAttribute('aria-expanded'),'true');
  assert.equal(await page.locator('.vs-connection small').innerText(),'待重新连接');
  assert.deepEqual(await page.locator('.vs-runtime-states strong').allInnerTexts(),['待连接','待连接']);
  assert.match(await page.locator('.vc-thread .idle-note').innerText(),/飞书账号待核验/);
  assert.match(await page.locator('.vc-thread .review-status').innerText(),/已保留草稿/);
  assert.equal(await button('重新起草').isDisabled(),true);
  assert.equal(await button('重新核对').isDisabled(),true);
  assert.equal(await button('确认发送').count(),0);
  await page.mouse.move(0,0);
  await page.screenshot({path:join(work,'review-reconnect.png'),animations:'disabled'});
  await unreadGroup.click();
  assert.equal(await unreadGroup.getAttribute('aria-expanded'),'false');
  assert.equal(await pendingGroup.locator('.row').count(),4);
  const beforeReconnect=commands.filter(c=>c.startsWith('connection.')).length;
  await click('重新连接飞书');
  await dialog.getByRole('button',{name:'重新连接',exact:true}).waitFor();
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(commands.filter(c=>c.startsWith('connection.')).length,beforeReconnect);
  assert.equal(modelRequests.length,6);
  assert.equal(sends.length,1);
  await nav('概览');
  await page.locator('.vo').waitFor();
  // The sealed JS service has no reaction writes. Exercise a native approval
  // projection and capture only the explicit decisions sent by Vue.
  {
    const state=structuredClone(groupNotice);
    const task=state.agent.tasks.find(t=>t.taskId===notice.taskId);
    const a=state.agent.approvals.find(a=>a.taskId===task.taskId && a.status==='pending');
    const args={chatId:task.chatId,parentMessageId:'om_reaction',emojiType:'OK'};
    Object.assign(a,{approvalId:'reaction-old',toolName:'messages_react',incoming:'可以呀',arguments:args,
      callId:'reaction-call',expiresAtMs:Date.now()+600000});
    Object.assign(task,{incoming:a.incoming,mentionsAll:false,source:{type:'message',messageIds:[args.parentMessageId]},
      pendingCalls:[{name:a.toolName,id:a.callId,arguments:args}]});
    state.connection.scopeGranted.push(reactionScope);
    state.agent.replySettings={scope:'both',delivery:'auto'};
    const decisions=[];
    reactionReview=({method,params})=>{
      if (method==='snapshot') return state;
      assert.equal(method,'approvals.decide');
      decisions.push(params);
      if (params.decision==='recheck') {
        assert.deepEqual(params,{approvalId:'reaction-old',decision:'recheck'});
        Object.assign(a,{approvalId:'reaction-new',status:'pending',canRecheck:false,expiresAtMs:Date.now()+600000});
      } else {
        assert.deepEqual(params,{approvalId:'reaction-new',decision:'approve'});
        a.status='approved';
        Object.assign(task,{status:'completed',reason:null,pendingCalls:[],steps:[{name:'messages_react',status:'completed'}]});
      }
      return state;
    };
    await page.evaluate(s=>globalThis.pushState(s),state);
    await button('审阅回应').waitFor();
    assert.equal(await inbox.locator('.proposal p').innerText(),'👌 OK');
    await click('审阅回应');
    const add=dialog.getByRole('button',{name:'确认添加',exact:true});
    await add.waitFor();
    assert.match(await dialog.innerText(),/建议表情回应.*👌 OK.*可以呀/s);
    assert.equal(await dialog.locator('textarea,input').count(),0);
    assert.equal(await dialog.getByRole('button',{name:'改用文字'}).isEnabled(),true);
    await page.mouse.move(0,0);
    await screenshot('reaction-review');
    await add.press('Control+Enter');
    assert.deepEqual(decisions,[]);
    Object.assign(a,{status:'expired',canRecheck:true,expiresAtMs:Date.now()-1});
    await page.evaluate(s=>globalThis.pushState(s),state);
    await button('重新核对').waitFor();
    assert.equal(await add.count(),0);
    await click('重新核对');
    await add.waitFor();
    assert.deepEqual(decisions,[{approvalId:'reaction-old',decision:'recheck'}]);
    await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await dialog.waitFor({state:'hidden'});
    await nav('会话');
    await button('确认添加').waitFor();
    assert.match(await page.locator('.vc-thread .reaction-preview').innerText(),/👌 OK.*可以呀/s);
    assert.equal(await page.getByRole('textbox',{name:'回复草稿'}).count(),0);
    const limited=structuredClone(state);
    Object.assign(limited.connection,{oauthState:'partial',scopeMissing:[reactionScope],
      scopeGranted:limited.connection.scopeGranted.filter(scope=>scope!==reactionScope)});
    await page.evaluate(s=>globalThis.pushState(s),limited);
    await button('补充授权').waitFor();
    assert.equal(await button('确认添加').isDisabled(),true);
    const beforeRepair=commands.filter(c=>c.startsWith('connection.')).length;
    await click('补充授权');
    await dialog.getByRole('button',{name:'前往飞书授权'}).waitFor();
    await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await dialog.waitFor({state:'hidden'});
    assert.equal(commands.filter(c=>c.startsWith('connection.')).length,beforeRepair);
    assert.deepEqual(decisions,[{approvalId:'reaction-old',decision:'recheck'}]);
    await page.evaluate(s=>globalThis.pushState(s),state);
    await button('补充授权').waitFor({state:'hidden'});
    await click('确认添加');
    await button('确认添加').waitFor({state:'hidden'});
    assert.deepEqual(decisions,[{approvalId:'reaction-old',decision:'recheck'},{approvalId:'reaction-new',decision:'approve'}]);
    assert.equal(modelRequests.length,6);
    assert.equal(sends.length,1);
    await nav('概览');
    await page.locator('.vo').waitFor();
    reactionReview=undefined;
  }
  conversationReview=humanHandlingFixture(page,work,groupNotice,notice.taskId);
  await conversationReview.check(nav);
  conversationReview=optionalReplyFixture(page,work,groupNotice,notice.taskId);
  await conversationReview.check();
  conversationReview=undefined;
  assert.deepEqual([sends.length,modelRequests.length],[1,6]);
  viewAttached=true;
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await click('近 7 天');assert.equal(await page.locator('.vo .bin').count(),7);
  assert.equal(Number(await page.locator('.vo .totals strong').first().innerText()),service.snapshot().data.traffic.days.reduce((n,d)=>n+d.p2p+d.group,0));
  await click('今天');
  await page.screenshot({path:join(work,'overview.png')});
  await click('审阅回复');await dialog.getByRole('textbox',{name:'回复草稿'}).fill('先保留修改。');
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();await dialog.waitFor({state:'hidden'});
  assert.equal(sends.length,1);
  await nav('会话');await click('待处理');
  assert.equal(await page.getByRole('textbox',{name:'回复草稿'}).inputValue(),'先保留修改。');
  await button('审阅回复').waitFor({timeout:10000});
  assert.equal(modelRequests.length,6);assert.equal(sends.length,1);
  assert.deepEqual(modelRequests[5].tools.map(x=>x.name),['messages_reply']);
  const inline=page.getByRole('textbox',{name:'回复草稿'});await inline.fill('请把链接发来。');
  await click('转为任务');
  await button('确认转为任务').waitFor();
  await click('取消');
  assert.equal(await inline.inputValue(),'请把链接发来。');
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  assert.equal(await inline.inputValue(),'请把链接发来。');
  // Reauthorizing the same account keeps the approval, not an unsent edit.
  // Change the fixture's session too, so a background refresh during the
  // edit cannot revert the simulated login ahead of the second transition.
  const originalSession = service.connection.sessionId;
  const inlineReview = page.getByRole('checkbox',{name:'核验后复盘修改稿'});
  await inlineReview.uncheck();
  service.connection.sessionId = randomUUID();
  service.changed();await events;
  assert.equal(await inline.inputValue(),'可以，麻烦发一下链接。');
  assert.equal(await inlineReview.count(),0);
  await inline.fill('重新登录后的新修改。');
  assert.equal(await inlineReview.isChecked(),true);
  service.connection.sessionId = originalSession;
  service.changed();await events;
  assert.equal(await inline.inputValue(),'可以，麻烦发一下链接。');
  await inline.fill('请把链接发来。');
  assert.equal(sends.length,1);
  await page.screenshot({path:join(work,'inbox.png')});
  await click('提炼记忆');
  await dialog.getByText('已选 3 条').waitFor();
  await dialog.getByRole('heading',{name:'提炼记忆',exact:true}).waitFor();
  assert.doesNotMatch(await dialog.innerText(),/离线预览|不调用模型|不保存数据/);
  const priorLearningCalls=commands.filter(c=>c==='agent.learnNow').length;
  const summaryTabs=dialog.getByRole('group',{name:'消息范围'});
  assert.deepEqual(await summaryTabs.getByRole('button').allTextContents(),['当前对话','查找消息']);
  assert.doesNotMatch(await dialog.innerText(),/当前话题|前后消息|查找往期案例|自选时间|案例复盘|知识规则/);
  assert.equal(await dialog.getByRole('combobox',{name:'记忆类型'}).count(),0);
  await click('查找消息');
  assert.ok(await button('查找').isDisabled());
  await dialog.getByLabel('查找本会话历史消息').fill('文档 适用范围');
  await click('查找');
  const found=dialog.getByLabel('本机查找结果');
  await found.getByText('适用范围').waitFor();
  assert.equal(await button('生成记忆建议').count(),0);
  assert.deepEqual(summaryReads.at(-1),{mode:'search',query:'文档 适用范围'});
  await screenshot('history-search');
  await found.getByRole('button',{name:/查看对话/}).click();
  await dialog.getByText('已选 2 条').waitFor();
  assert.doesNotMatch(await dialog.innerText(),/中午一起吃饭/);
  assert.match(await dialog.innerText(),/选定消息/);
  assert.equal(commands.filter(c=>c==='agent.learnNow').length,priorLearningCalls);
  await click('返回结果');
  await found.waitFor();
  await dialog.getByLabel('查找本会话历史消息').fill('另一个问题');
  assert.equal(await found.count(),0);
  await dialog.getByLabel('查找本会话历史消息').fill('');
  await click('时间范围');
  const testDay=new Date(reviewTime).getFullYear()+'-12-21T';
  await dialog.getByLabel('开始时间').fill(testDay+'15:42');
  await dialog.getByLabel('结束时间').fill(testDay+'15:40');
  const beforeInvalid=summaryReads.length;
  await click('查找');
  assert.equal(await dialog.getByRole('alert').innerText(),'请核对开始时间和结束时间。');
  assert.equal(summaryReads.length,beforeInvalid);
  await dialog.getByLabel('结束时间').fill(testDay+'15:44');
  await click('查找');
  await dialog.getByText('已选 3 条').waitFor();
  assert.deepEqual(summaryReads.at(-1),{mode:'range',...period});
  await dialog.getByLabel('查找本会话历史消息').fill('文档 适用范围');
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.equal(await button('生成记忆建议').count(),0);
  await dialog.getByLabel('查找本会话历史消息').press('Enter');
  await found.waitFor();
  assert.deepEqual(summaryReads.at(-1),{mode:'search',query:'文档 适用范围',...period});
  await screenshot('conversation-search');
  await found.getByRole('button',{name:/查看对话/}).click();
  await dialog.getByText('已选 2 条').waitFor();
  assert.deepEqual(summaryReads.at(-1),{mode:'topic',anchorId:'om_scope',...period});
  assert.doesNotMatch(await dialog.innerText(),/中午一起吃饭/);
  await click('当前对话');
  await dialog.getByText('已选 3 条').waitFor();
  assert.equal(summaryReads.at(-1).fromMs,undefined);
  assert.equal(commands.filter(c=>c==='agent.learnNow').length,priorLearningCalls);
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  // A per-chat opt-out must also take effect while previewing a selection.
  await click('提炼记忆');
  await dialog.getByText('已选 3 条').waitFor();
  const restricted=structuredClone(nativeView(service.snapshot()));
  Object.assign(restricted.agent.policies.find(p=>p.chatId==='oc_group'),{enabled:false,revoked:true,inherited:false});
  await page.evaluate(s=>globalThis.pushState(s),restricted);
  await dialog.waitFor({state:'hidden'});
  assert.ok(await button('提炼记忆').isDisabled());
  assert.match(await button('提炼记忆').getAttribute('title'),/已单独停用处理/);
  assert.equal(recap,undefined);
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await page.locator('.history .bubble').filter({hasText:'能帮我看一下文档吗？'}).last().click({button:'right'});
  assert.equal(await button('当前对话').getAttribute('aria-pressed'),'true');
  await dialog.getByText('已选 3 条').waitFor();
  assert.deepEqual(summaryReads.at(-1),{mode:'topic',anchorId:'om_auto'});
  await dialog.getByRole('checkbox').nth(1).uncheck();
  await dialog.getByText('已选 2 条').waitFor();
  assert.equal(await dialog.locator('.summary-rows strong.message-run').innerText(),'适用范围');
  await screenshot('conversation-summary');
  await click('生成记忆建议');
  const recapTabs=dialog.getByRole('group',{name:'待核对建议'});
  const recapKnowledge=recapTabs.getByRole('button',{name:'1 · 知识库'});
  const recapPreference=recapTabs.getByRole('button',{name:'2 · 个人偏好'});
  const editRecap=dialog.getByRole('textbox',{name:'记忆内容'});
  assert.equal(await recapKnowledge.getAttribute('aria-pressed'),'true');
  assert.equal(await recapPreference.getAttribute('aria-pressed'),'false');
  assert.equal(await editRecap.inputValue(),'分享文档前核对适用范围。');
  const recapType=dialog.getByRole('combobox',{name:'记忆类型'});
  const insets=await dialog.locator('.summary-caption :is(button.choose,button.memory-scope)').evaluateAll(buttons=>
    buttons.map(button=>button.getBoundingClientRect().right-button.querySelector('svg:last-child').getBoundingClientRect().right));
  assert.equal(insets.length,2);
  assert.ok(insets.every(pixels=>pixels>=12),'both memory pickers need space after the chevron');
  const kindWidth=await recapType.evaluate(button=>button.offsetWidth);
  assert.doesNotMatch(await dialog.innerText(),/离线预览|不调用模型|不保存数据/);
  assert.equal(await recapType.innerText(),'知识库');
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  assert.doesNotMatch(await dialog.innerText(),hiddenMetadata);
  await recapType.click();
  assert.deepEqual(await dialog.getByRole('option').allInnerTexts(),['知识库','个人偏好']);
  await dialog.getByRole('option',{name:'个人偏好',exact:true}).click();
  assert.equal(await recapType.innerText(),'个人偏好');
  assert.equal(await recapType.evaluate(button=>button.offsetWidth),kindWidth,'changing memory type must not shift the scope picker');
  assert.ok(await recapType.locator('span').evaluate(label=>label.scrollWidth<=label.clientWidth),'show the full four-character memory type');
  await chooseGlobal(dialog);
  await recapType.click();
  await dialog.getByRole('option',{name:'知识库',exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  assert.equal(await editRecap.inputValue(),'分享文档前核对适用范围。');
  await editRecap.fill('分享文档前先核对适用范围和接收方。');
  await dialog.getByText('查看本条引用的 2 条原文').click();
  assert.equal(await dialog.locator('.summary-rows strong.message-run').innerText(),'适用范围');
  assert.match(await dialog.innerText(),/能帮我看一下文档吗/);
  assert.doesNotMatch(await dialog.innerText(),/中午一起吃饭/);
  await screenshot('conversation-summary-review');
  await recapPreference.click();
  assert.equal(await recapPreference.getAttribute('aria-pressed'),'true');
  assert.equal(await recapType.innerText(),'个人偏好');
  assert.equal(await editRecap.inputValue(),'回复先说结论，再列依据。');
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  await editRecap.fill('回复先说结论，接着说明理由。');
  await chooseGlobal(dialog);
  await dialog.getByText('查看本条引用的 1 条原文').click();
  assert.match(await dialog.innerText(),/我习惯回复时先说结论/);
  assert.doesNotMatch(await dialog.innerText(),/能帮我看一下文档吗|中午一起吃饭/);
  await screenshot('conversation-summary-preference');
  await recapKnowledge.focus();
  await page.keyboard.press('Enter');
  assert.equal(await recapType.innerText(),'知识库');
  assert.equal(await editRecap.inputValue(),'分享文档前先核对适用范围和接收方。');
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  await chooseGlobal(dialog);
  await recapPreference.click();
  assert.equal(await picker(dialog).innerText(),'全部会话');
  await recapKnowledge.click();
  assert.equal(await picker(dialog).innerText(),'全部会话');
  await click('确认写入');
  await recapTabs.waitFor({state:'hidden'});
  assert.deepEqual(recapSaved,[{memoryId:'tmp-summary',action:'confirm',category:'knowledge',text:'分享文档前先核对适用范围和接收方。',scope:'global',allowedChatIds:[]}]);
  assert.equal(await recapType.innerText(),'个人偏好');
  assert.equal(await editRecap.inputValue(),'回复先说结论，接着说明理由。');
  assert.equal(await picker(dialog).innerText(),'全部会话');
  assert.ok(await editRecap.evaluate(el=>el===document.activeElement));
  await screenshot('conversation-summary-remaining');
  await click('确认写入');
  await dialog.waitFor({state:'hidden'});
  assert.equal(recapSaved.length,2);
  assert.deepEqual(recapSaved[1],{memoryId:'tmp-pref',action:'confirm',category:'preference',text:'回复先说结论，接着说明理由。',scope:'global',allowedChatIds:[]});
  assert.deepEqual(recapReads,['tmp-summary','tmp-pref','tmp-pref']);
  assert.equal(commands.filter(c=>c==='agent.learnNow').length,priorLearningCalls+1);
  await click('提炼记忆');
  await dialog.getByText('已选 3 条').waitFor();
  await dialog.getByRole('checkbox').nth(1).uncheck();
  await click('生成记忆建议');
  await dialog.getByRole('status').filter({hasText:'已有相似记忆，或这段来源已被忽略或删除。'}).waitFor();
  assert.equal(await editRecap.count(),0);
  assert.equal(await dialog.getByRole('button',{name:'确认写入'}).count(),0);
  assert.equal(recapSaved.length,2);
  assert.equal(recapReads.length,3);
  assert.equal(commands.filter(c=>c==='agent.learnNow').length,priorLearningCalls+2);
  await screenshot('conversation-summary-empty');
  await dialog.getByRole('button',{name:'完成',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(await inline.inputValue(),'请把链接发来。');
  assert.equal(modelRequests.length,6);assert.equal(sends.length,1);
  await chat('产品讨论群').focus();await page.keyboard.press('Enter');
  assert.ok(await inline.evaluate(el=>el===document.activeElement));
  await page.keyboard.press('Enter');assert.equal(sends.length,1);
  await inline.fill('请把链接发来。');
  await click('审阅回复');await dialog.getByText('能帮我看一下文档吗？',{exact:true}).waitFor();
  assert.equal(await button('确认发送').isDisabled(),true);
  await click('稍后决定');await nav('会话');
  assert.equal(service.snapshot().chats.find(c=>c.chatId==='oc_group').muted,true);
  await click('待处理');await search.fill('林悦');await chat('林悦').waitFor();await search.fill('');
  assert.equal(await chat('林悦').count(),0);
  assert.equal(await chat('产品讨论群').count(),1,'muting a chat cannot hide an existing draft');
  assert.equal(await chat('产品讨论群').locator('.unread-badge').count(),0);
  await page.screenshot({path:join(work,'muted.png')});
  groupMuted=false;
  await click('待处理');await chat('产品讨论群').filter({hasText:'能帮我看一下文档吗？'}).click();
  await page.locator('.history .at').waitFor();
  assert.equal(await inline.inputValue(),'请把链接发来。');
  await page.keyboard.press('Meta+k');assert.ok(await search.evaluate(el=>el===document.activeElement));
  await search.fill('林悦');assert.equal(await inline.count(),0);await chat('林悦').waitFor();await search.fill('');
  assert.equal(await inline.inputValue(),'请把链接发来。');
  await page.setViewportSize({width:960,height:700});
  await page.screenshot({path:join(work,'compact.png')});
  assert.ok(await page.locator('.vc-workspace').evaluate(el=>[el,...el.querySelectorAll('.vc-list,.vc-thread,.draft,.draft-actions,.detail-title')].every(n=>n.scrollWidth<=n.clientWidth+1)));
  await page.emulateMedia({colorScheme:'dark'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='dark');
  await page.screenshot({path:join(work,'compact-dark.png')});
  await page.emulateMedia({colorScheme:'light'});
  await page.setViewportSize({width:1248,height:900});
  await click('审阅回复');await dialog.getByText('能帮我看一下文档吗？',{exact:true}).waitFor();
  await click('稍后决定');
  assert.equal(commands.filter(m=>m==='reading.run').length,2,'only the two explicit single-message repairs');
  assert.equal(sends.length,1);
  await nav('会话');await click('待处理');await click('无需回复');
  await button('无需回复').waitFor({state:'hidden'});
  const broadcastCard=page.locator('.vc-thread .review-status');
  const beforeBroadcast=[sends.length,modelRequests.length];
  await page.locator('.vs-notice-banner').waitFor({state:'hidden'});
  showingBroadcast=true;
  for(const [version,action,label] of [[1,'dismiss','无需理会'],[2,'redraft','交给青雀']]){
    await events;
    service.bump();
    const upgrade=structuredClone(nativeView(service.snapshot()));
    Object.assign(upgrade.agent,{broadcastNeedsDecision:true,replySettings:{scope:'both',delivery:'auto'},
      tasks:[{...notice,taskId:'broadcast-choice',status:'waiting_owner',ownerReview:'broadcast',
        informationVersion:version,pendingCalls:[],mentionsAll:true}],approvals:[]});
    upgrade.data.messageCount++;
    await page.evaluate(s=>globalThis.pushState(s),upgrade);
    await broadcastCard.getByText('青雀会先起草，等你确认后再发送。').waitFor();
    assert.deepEqual(await broadcastCard.getByRole('button').allInnerTexts(),['无需理会','交给青雀']);
    assert.equal(await broadcastCard.getByRole('textbox').count(),0);
    await page.getByText('@我 时自动回复，@所有人 由你决定',{exact:true}).waitFor();
    await page.locator('.history .at').filter({hasText:'@所有人'}).waitFor();
    if(version===1) await page.screenshot({path:join(work,'broadcast-choice.png'),animations:'disabled'});
    await click(label);
    await broadcastCard.waitFor({state:'hidden'});
    assert.deepEqual(broadcastActions.at(-1),{action,taskId:'broadcast-choice',version,note:''});
  }
  showingBroadcast=false;
  assert.equal(broadcastActions.length,2);
  assert.deepEqual([sends.length,modelRequests.length],beforeBroadcast);
  await nav('概览');
  const grantBefore=service.globalRead(),policyBefore=service.snapshot().agent.defaultPolicy;
  const agentChanges=()=>commands.filter(m=>m==='agent.configure').length;
  const beforePause=agentChanges();
  assert.equal(await agent.isChecked(),true);
  await collector.click();await until(()=>service.globalRead().collectionPaused===true && !service.snapshot().agent.enabled);
  await events;
  assert.equal(service.inbox.current(),null);
  assert.equal(await collector.isChecked(),false);
  assert.equal(await agent.isChecked(),false);
  assert.equal(await agent.isDisabled(),true);
  assert.equal(await agent.getAttribute('title'),'请先恢复自动收集');
  assert.equal(agentChanges(),beforePause,'a single pause request must stop both');
  await collector.click();await until(()=>service.globalRead().collectionPaused===false);
  assert.deepEqual(service.globalRead(),{...grantBefore,collectionPaused:false});
  assert.deepEqual(service.snapshot().agent.defaultPolicy,policyBefore);
  assert.equal(service.snapshot().agent.enabled,false);
  assert.equal(await agent.isChecked(),false);
  assert.equal(agentChanges(),beforePause);
  await agent.click();await until(()=>service.snapshot().agent.enabled);
  await agent.click();await until(()=>!service.snapshot().agent.enabled);
  assert.equal(await collector.isChecked(),true);
  await click('管理');await screenshot('overview-controls');
  assert.equal(await dialog.getByRole('switch').count(),1);
  assert.equal(await dialog.getByRole('combobox').count(),2);
  assert.doesNotMatch(await dialog.innerText(),/全局规则|自动收集|全部停止/);
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  const cloudReading=dialog.getByRole('switch',{name:'自动阅读云文档',exact:true});
  assert.equal(await cloudReading.isChecked(),false);
  await cloudReading.click();
  assert.equal(await cloudReading.isChecked(),true);
  await dialog.getByRole('button',{name:'保存并选择权限',exact:true}).waitFor();
  await cloudReading.press('Space');
  assert.equal(await cloudReading.isChecked(),false);
  await dialog.getByRole('button',{name:'保存',exact:true}).waitFor();
  assert.deepEqual(replyChanges,[],'toggling without saving must not change permissions');
  assert.doesNotMatch(await dialog.innerText(),/从我的发言中识别待办|在持续收信的会话中|接管后仍可识别|开启持续收信并授权自主代理后可用/);
  const scope=dialog.getByRole('combobox',{name:'回复范围'}),delivery=dialog.getByRole('combobox',{name:'发送方式'});
  const pick=async (trigger,name)=>{
    await trigger.click();
    await dialog.getByRole('option',{name,exact:true}).click();
    assert.equal(await trigger.innerText(),name);
  };
  assert.equal(await scope.innerText(),'私聊和群内 @我');assert.equal(await delivery.innerText(),'逐条确认');
  await delivery.click();await screenshot('delivery');await page.keyboard.press('Escape');
  await pick(scope,'仅私聊');await pick(delivery,'自动发送');
  await click('保存并启用自动发送');await dialog.waitFor({state:'hidden'});
  assert.deepEqual(service.snapshot().agent.replySettings,{scope:'direct',delivery:'auto'});
  assert.equal(service.snapshot().agent.enabled,false);assert.ok(await collector.isChecked());
  await click('管理');assert.equal(await scope.innerText(),'仅私聊');assert.equal(await delivery.innerText(),'自动发送');
  await pick(scope,'私聊和群内 @我');await pick(delivery,'逐条确认');await save();
  assert.deepEqual(service.snapshot().agent.replySettings,{scope:'both',delivery:'review'});
  assert.deepEqual(replyChanges,[{scope:'direct',delivery:'auto'},{scope:'both',delivery:'review'}]);
  assert.equal(service.snapshot().agent.enabled,false);
  await nav('会话');await click('待处理');
  assert.match(await page.locator('.empty-detail').innerText(),/确认发送.*补充信息.*核对结果.*自主代理已关闭/s);
  await page.screenshot({path:join(work,'pending-empty.png')});
  const readyInbox=structuredClone(nativeView(service.snapshot()));
  readyInbox.agent.enabled=true;
  readyInbox.autonomousEnabled=true;
  await page.evaluate(s=>globalThis.pushState(s),readyInbox);
  await page.locator('.empty-detail p:nth-child(2)').waitFor({state:'detached'});
  assert.doesNotMatch(await page.locator('.empty-detail').innerText(),/当前处理|未回复的事项会保留/);
  await page.screenshot({path:join(work,'pending-ready.png'),animations:'disabled'});
  reviewVersions={memoryVersion:'organize-zero',proposalVersion:'organize-pending'};
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await nav('记忆');await click('配置');
  const previousSaves=commands.filter(m=>m==='agent.learning').length;
  conflictOnLearning=true;
  const learningSwitch=dialog.getByRole('switch',{name:'回复学习'});
  const schedule=dialog.getByRole('switch',{name:'定期总结'});
  const weekly=dialog.getByRole('switch',{name:'每周自动整理'});
  const organize=dialog.getByRole('button',{name:'整理一次'});
  const hour=dialog.getByRole('combobox',{name:'每日总结'});
  const weekday=dialog.getByRole('combobox',{name:'每周整理'});
  const weeklyHour=dialog.getByRole('combobox',{name:'整理时间'});
  assert.ok(!await learningSwitch.isChecked());
  assert.equal(await dialog.getByRole('combobox').count(),0);
  const beforeOrganization=[modelRequests.length,sends.length,commands.filter(m=>m==='agent.learnNow').length];
  const unrelatedWrites=()=>commands.filter(method=>['memory.manage','memory.delete','memory.save'].includes(method)).length;
  const writesBeforeScan=unrelatedWrites();
  assert.match(await dialog.innerText(),/Fixture.*定期学习模型/);
  for(const blocked of [{paused:true},{sleeping:true},{ready:false}]){
    const snapshot=structuredClone(nativeView(service.snapshot()));
    Object.assign('ready' in blocked?snapshot.model:snapshot.runtime,blocked);
    await page.evaluate(s=>globalThis.pushState(s),snapshot);
    assert.ok(await organize.isDisabled());
  }
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  assert.ok(await organize.isEnabled());
  await organize.click();
  await button('整理中…').waitFor();
  assert.ok(await button('整理中…').isDisabled());
  assert.ok(await button('保存').isDisabled());
  organizationDelay.resolve();
  await dialog.getByText('已确认记忆暂无新的整理建议。').waitFor();
  assert.equal(await dialog.getByRole('button',{name:'查看建议'}).count(),0);
  assert.ok(!await learningSwitch.isChecked());
  await learningSwitch.click();assert.ok(await schedule.isChecked());
  assert.ok(await weekly.isChecked());
  await schedule.click();assert.equal(await hour.count(),0);
  await pick(weekday,'周三');await pick(weeklyHour,'08:00');
  await screenshot('weekly-only');
  await weekly.click();assert.equal(await dialog.getByRole('combobox').count(),0);
  await screenshot('manual-only');
  reviewVersions=undefined;
  organizationCase=memorySuggestionsFixture(page,work,service.activeKey,clock);
  service.changed();await events;
  async function beginOrganization(){
    const next=organizations.length+1;
    await organize.click();
    await until(()=>organizations.length===next&&memoryOrganization?.running);
    const busy=dialog.getByRole('button',{name:'整理中…'});
    await busy.waitFor();
    assert.equal(await busy.getAttribute('aria-busy'),'true');
    assert.ok(await busy.isDisabled());
  }
  await beginOrganization();
  await dialog.getByText(/整理第 1 \/ 3 批已确认的记忆/).waitFor();
  memoryOrganization={...memoryOrganization,currentBatch:2};
  service.changed();await events;
  await dialog.getByText(/整理第 2 \/ 3 批已确认的记忆/).waitFor();
  await screenshot('organization-progress');
  memoryOrganization={...memoryOrganization,running:false,groups:organizationCase.organize()};
  service.changed();await events;
  await dialog.getByText('发现 4 组整理建议。').waitFor();
  assert.equal(organizations.length,2);
  await screenshot('organized');
  await organizationCase.fromConfig(page.getByRole('dialog',{name:'学习配置',exact:true}));
  assert.ok(await learningSwitch.isChecked()&&!await weekly.isChecked()&&!await schedule.isChecked());
  assert.equal(service.snapshot().agent.learning.enabled,false);
  assert.equal(commands.filter(m=>m==='agent.learning').length,previousSaves);
  assert.deepEqual([modelRequests.length,sends.length,commands.filter(m=>m==='agent.learnNow').length],beforeOrganization);
  await schedule.click();assert.ok(await hour.isEnabled());
  assert.equal(await weeklyHour.count(),0);assert.equal(await weekday.count(),0);
  await schedule.click();await weekly.click();
  assert.equal(await weekday.innerText(),'周三');assert.equal(await weeklyHour.innerText(),'08:00');
  await schedule.click();await screenshot('config');
  assert.doesNotMatch(await dialog.innerText(),/每日学习上限|每月整理|每周合并/);
  assert.ok(await dialog.getByRole('combobox',{name:'每周整理'}).isEnabled());
  await hour.click();await page.keyboard.press('Escape');assert.equal(await dialog.getByRole('listbox').count(),0);
  assert.ok(await dialog.isVisible());
  const nextHour=(new Date(clock).getHours()+1)%24;
  await pick(hour,String(nextHour).padStart(2,'0')+':00');
  await beginOrganization();
  const organizationError='模型整理未完成，原有建议已保留。';
  memoryOrganization={...memoryOrganization,running:false,error:organizationError};
  service.changed();await events;
  await dialog.getByRole('alert').filter({hasText:organizationError}).waitFor();
  await screenshot('organization-error');
  assert.equal(organizations.length,3);
  assert.equal(commands.filter(m=>m==='agent.learning').length,previousSaves);
  await click('同意并开启');await dialog.waitFor({state:'hidden'});
  assert.ok(service.snapshot().agent.learning.enabled);
  assert.equal(await button('整理一次').count(),0);
  assert.deepEqual(weeklySettings,{weekly:true,weeklyHour:8});
  assert.equal(service.snapshot().agent.learning.weekDay,3);
  await page.getByText(/每周三 08:00 整理/).waitFor();
  assert.equal(commands.filter(m=>m==='agent.learning').length,previousSaves+2,'a single click retries the interrupted save once');
  assert.ok(!('limit' in service.snapshot().agent.learning)&&!('monthDay' in service.snapshot().agent.learning));
  await organizationCase.fromPage();
  assert.equal(unrelatedWrites(),writesBeforeScan);
  assert.deepEqual([modelRequests.length,sends.length,commands.filter(m=>m==='agent.learnNow').length],beforeOrganization);
  memoryOrganization=undefined;
  weeklySettings={...weeklySettings,weeklyNeedsConfirmation:true};
  service.changed();await events;
  await click('配置');
  await dialog.getByText(/每周自动整理改用定期学习模型/).waitFor();
  assert.ok(await weekly.isChecked()&&await organize.isEnabled());
  await screenshot('weekly-consent');
  await click('保存');await dialog.waitFor({state:'hidden'});
  assert.deepEqual(weeklySettings,{weekly:true,weeklyHour:8});
  assert.equal(organizations.length,3,'saving consent must not start another manual run');
  memoryOrganization={runId:randomUUID(),manual:false,running:false,error:organizationError};
  service.changed();await events;
  await page.getByRole('alert').filter({hasText:'每周整理未完成'}).getByText(organizationError).waitFor();
  organizationCase=undefined;
  memoryOrganization=undefined;
  service.changed();await events;
  const stored=service.agent.journal.config(service.activeKey);
  service.agent.storage.set('learning:'+service.activeKey,{...stored,modelFingerprint:'b'.repeat(64)});
  service.changed();await events;
  await click('配置');assert.match(await dialog.innerText(),/学习模型已变更/);
  assert.equal(await button('同意并开启').count(),0);
  await click('确认并启用');await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.learning.modelFingerprint,fixtureModel.fingerprint);
  assert.equal(service.snapshot().agent.learning.hour,nextHour);
  assert.equal(service.snapshot().agent.enabled,false);
  await page.screenshot({path:join(work,'learning.png')});
  clock+=33000;
  messages.push(syntheticMessage({id:'om_report',chatId:'oc_fixture',atMs:clock-2000,text:'能给我发一份报告吗？'}),
   syntheticMessage({id:'om_manual',chatId:'oc_fixture',atMs:clock-1200,text:'可以，我明天把报告给你。',senderId:openId}),
   syntheticMessage({id:'om_chat',chatId:'oc_group',atMs:clock-1000,text:'普通群聊'}));
  const cycle=async()=>{await service.inbox.run();await service.settle();await events;};
  await cycle();await cycle();
  assert.ok(service.store().listMessages('oc_fixture').some(m=>m.messageId==='om_manual'));
  assert.equal(service.snapshot().data.workCount,0);assert.equal(modelRequests.length,6);
  assert.equal(service.snapshot().agent.learning.ready,1);
  assert.equal(service.snapshot().agent.enabled,false);
  assert.ok(await button('立即学习').isEnabled());
  assert.doesNotMatch(await page.locator('.memory').innerText(),/处理已暂停，回复仅保存在本机/);
  await page.getByRole('heading',{name:'1 条消息记录待总结'}).waitFor();
  const deferredLearning=structuredClone(nativeView(service.snapshot()));
  Object.assign(deferredLearning.agent.learning,{includeImages:true,ready:2,messages:2,manualCount:1,deferredImageSamples:1});
  await page.evaluate(s=>globalThis.pushState(s),deferredLearning);
  const kept=page.getByText('1 条记录超出单轮图片读取额度，已保留。',{exact:true});
  await kept.waitFor();
  assert.ok(await button('立即学习').isEnabled());
  assert.ok(await kept.evaluate(el=>el.scrollWidth<=el.clientWidth));
  await page.screenshot({path:join(work,'learning-images-deferred.png'),animations:'disabled'});
  Object.assign(deferredLearning.agent.learning,{ready:1,messages:1,manualCount:0});
  await page.evaluate(s=>globalThis.pushState(s),deferredLearning);
  assert.ok(await button('立即学习').isDisabled());
  assert.equal(await button('立即学习').getAttribute('title'),await kept.innerText());
  const failedLearning=structuredClone(nativeView(service.snapshot()));
  failedLearning.agent.learning.error='记忆建议引用的编号与本批样本不符。本批 1 条样本已保留，可重新学习。';
  await page.evaluate(s=>globalThis.pushState(s),failedLearning);
  await kept.waitFor({state:'hidden'});
  const warning=page.locator('.study-error[role="alert"]');
  await warning.getByText('学习未完成').waitFor();
  assert.ok(await warning.evaluate(el=>getComputedStyle(el).backgroundColor!=='rgba(0, 0, 0, 0)'));
  assert.ok(await button('立即学习').isEnabled());
  await page.screenshot({path:join(work,'learning-error.png'),animations:'disabled'});
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await warning.waitFor({state:'hidden'});
  assert.equal(await button('查看记录').count(),0);
  const samples=await service.handle({requestId:randomUUID(),method:'memory.list',params:{section:'samples',offset:0,limit:10}});
  assert.ok(samples.data.samples.some(s=>s.text==='可以，我明天把报告给你。'));
  await click('添加记忆');
  await dialog.getByRole('combobox',{name:'记忆类型'}).click();
  assert.deepEqual(await dialog.getByRole('option').allInnerTexts(),['知识库','个人偏好']);
  await page.keyboard.press('Escape');
  await dialog.getByRole('combobox',{name:'关联会话'}).click();
  await dialog.getByRole('textbox',{name:'搜索会话'}).fill('林悦');
  await dialog.getByRole('option',{name:'林悦'}).click();
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  assert.doesNotMatch(await dialog.innerText(),hiddenMetadata);
  await dialog.getByRole('textbox',{name:'内容'}).fill(ruleText);
  await chooseGlobal(dialog,true);
  await screenshot('knowledge-global');
  await dialog.getByRole('button',{name:'取消'}).click();await dialog.waitFor({state:'hidden'});
  await page.screenshot({path:join(work,'manual.png'),animations:'disabled'});
  // One button still binds to the current batch if standing delegation expires.
  const existingPolicy=service.agent.storage.policy(service.activeKey,'oc_fixture');
  service.agent.storage.savePolicy({...existingPolicy,expiresAtMs:clock-1});
  service.changed();await events;
  assert.ok(service.snapshot().agent.learning.confirmation);
  await button('立即学习').waitFor();
  assert.doesNotMatch(await page.locator('.memory').innerText(),/本次授权仅允许|授权本次学习|查看记录/);
  assert.equal(await page.locator('#learning-scope').count(),0);
  assert.equal(modelRequests.length,6);
  await click('立即学习');
  await until(()=>modelRequests.length===7&&service.snapshot().agent.learning.ready===0);
  assert.equal(await dialog.isVisible(),false);
  assert.equal(service.agent.storage.policy(service.activeKey,'oc_fixture').expiresAtMs,clock-1);
  service.agent.storage.savePolicy(existingPolicy);service.changed();await events;
  await badge(preferences).click();
  await page.getByText('先给判断，再给时间。',{exact:true}).waitFor();
  assert.equal(service.snapshot().agent.enabled,false);
  assert.equal(sends.length,1);
  assert.equal(service.snapshot().data.proposalCount,1);
  assert.equal(service.snapshot().data.memoryCount,2);
  await proposals.filter({hasText:'先给判断，再给时间。'}).getByRole('button',{name:'确认写入'}).click();
  await until(()=>service.snapshot().agent.memories.some(m=>m.source.type==='scheduled'&&m.trust==='owner'));
  assert.equal(modelRequests.length,7);
  assert.ok(service.snapshot().agent.tasks.some(t=>t.learning?.manual===true));
  if(await dialog.isVisible())await dialog.getByRole('button',{name:'关闭'}).click();
  await nav('概览');await agent.click();await until(()=>service.snapshot().agent.enabled);
  clock+=3600000;await cycle();assert.equal(modelRequests.length,7);
  await nav('概览');
  const learned=page.locator('.vo .note').filter({hasText:'先给判断，再给时间。'});
  await learned.waitFor();
  assert.equal(await learned.locator('b').innerText(),'个人偏好');
  const nextLearning=page.locator('.vo .study .next');
  assert.match(await nextLearning.innerText(),/下次学习/);
  await nextLearning.hover();
  await page.waitForFunction(()=>{
    const link=document.querySelector('.vo .study .next');
    return link && link.matches(':hover') && getComputedStyle(link).backgroundColor!=='rgba(0, 0, 0, 0)';
  });
  assert.ok(await nextLearning.evaluate(el=>{
    const box=el.getBoundingClientRect(),row=el.parentElement.getBoundingClientRect();
    return box.width<row.width && box.top>row.top && box.bottom<row.bottom && parseFloat(getComputedStyle(el).borderRadius)>0;
  }));
  await page.screenshot({path:join(work,'next-learning-hover.png'),animations:'disabled'});
  await page.locator('.vo .jobinfo').filter({hasText:'报告'}).click();
  await page.locator('.vs-task-choice').filter({hasText:'报告'}).click();
  await page.getByText('可以，我明天把报告给你。',{exact:true}).waitFor();
  assert.equal(await page.locator('.vs-task-choice').count(),1);
  await page.screenshot({path:join(work,'commitment.png')});
  await click('标记完成');await dialog.getByRole('button',{name:'确认完成'}).click();await dialog.waitFor({state:'hidden'});
  await nav('会话');await click('待处理');
  clock+=33000;messages.push(syntheticMessage({id:'om_decide',chatId:'oc_fixture',atMs:clock-1200,text:'周二上午和周三下午，哪个时间方便？'}));
  await cycle();await cycle();
  await page.locator('.askbox').getByText('你希望安排哪一天？',{exact:true}).waitFor();
  assert.equal(await page.locator('.askbox .directions').count(),0);
  assert.equal(await noteEditor.inputValue(),'');
  assert.ok(await button('起草回复').isDisabled());
  await changeNote('周二上午要开会。\n',2);
  await noteEditor.press('Enter');
  const offsets=await noteEditor.evaluate(async el=>{
    const frames=[];
    do {
      await new Promise(requestAnimationFrame);
      frames.push(el.scrollTop);
    } while (el.getAnimations().some(a=>a.transitionProperty==='height'));
    return frames;
  });
  assert.ok(offsets.every(y=>y===0),'the caret must not push earlier lines up during growth: '+offsets);
  await changeNote('',1);
  await noteEditor.fill('   ');
  assert.ok(await button('起草回复').isDisabled());
  await noteEditor.fill('两天都不方便');
  assert.ok(await button('起草回复').isEnabled());
  await noteEditor.fill('');
  assert.ok(await button('起草回复').isDisabled());
  assert.equal(await chat('林悦').locator('.tag').innerText(),'待你决定');
  await page.screenshot({path:join(work,'decision.png')});
  // The frozen JS worker does not retain new messages during a timed handoff.
  // Project a persisted Rust turn and exercise both ways to resume.
  const heldView=structuredClone(nativeView(service.snapshot()));
  const heldTask=heldView.agent.tasks.find(t=>t.source.messageIds.includes('om_decide'));
  const heldPolicy=heldView.agent.policies.find(p=>p.chatId===heldTask.chatId);
  const heldChat=heldView.chats.find(c=>c.chatId===heldTask.chatId);
  const dock=page.locator('.vc-thread .dock');
  const foot=page.locator('.vc-list .list-foot');
  const writesBeforeHold=commands.filter(c=>c==='tasks.inbox'||c==='agent.takeover').length;
  heldIncoming='授权之后还是这样';
  Object.assign(heldTask,{taskId:'held-turn',source:{type:'message',messageIds:['om_held']},incoming:heldIncoming,
    ownerReview:'owner_speaking',reason:'本人正在会话中，请核对这条新来信。',pendingCalls:[],question:undefined});
  heldPolicy.takenOver=heldChat.takenOver=true;
  heldPolicy.autoUntil=clock+1800000;
  await page.setViewportSize({width:960,height:700});
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await page.locator('.history .current .bubble').getByText(heldIncoming).waitFor();
  await button('起草回复').waitFor();
  assert.match(await dock.innerText(),/还没有草稿/);
  assert.doesNotMatch(await dock.innerText(),/本人正在|待你决定|补充|重新起草|生成草稿|授权之后|这样/);
  assert.equal(await dock.locator('textarea,.directions').count(),0);
  assert.doesNotMatch(await foot.innerText(),/↵|补充/);
  assert.equal(await chat('林悦').locator('.tag').innerText(),'待起草');
  assert.ok(await dock.evaluate(el=>[el,...el.querySelectorAll('.draft,.draft-actions')].every(n=>n.scrollWidth<=n.clientWidth+1)));
  await page.screenshot({path:join(work,'owner-paused.png'),animations:'disabled'});
  heldTask.reason='检测到本人发言，尚未确认已回复此事项。';
  heldPolicy.draftOnly=false;
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await dock.getByText('这条消息还需要回复吗？').waitFor();
  assert.equal(await chat('林悦').locator('.tag').innerText(),'待确认');
  assert.equal(await dock.locator('textarea,.directions').count(),0);
  assert.doesNotMatch(await dock.innerText(),/检测到|接管|暂停|补充|重新起草/);
  for(const label of ['我已回复','无需回复','起草回复']) assert.ok(await button(label).isEnabled());
  await page.screenshot({path:join(work,'owner-reply-check.png'),animations:'disabled'});
  heldTask.source.messageIds=['om_tried','om_held'];
  heldTask.informationVersion++;
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await dock.getByText('这 2 条消息还需要回复吗？').waitFor();
  await page.getByText('合并处理 2 条来信').waitFor();
  assert.equal(await page.locator('.vc-thread .msg.grouped').count(),2);
  assert.equal(await issues.count(),0);
  await page.screenshot({path:join(work,'owner-merged.png'),animations:'disabled'});
  await click('起草回复');
  await dock.getByRole('status').filter({hasText:'等待起草，尚未发送'}).waitFor();
  assert.equal(await dock.locator('textarea').count(),0);
  const prepared=structuredClone(queuedDraft);
  const picked=prepared.agent.tasks.find(t=>t.taskId===heldTask.taskId);
  picked.status='waiting_owner';
  const heldApproval=structuredClone(visualReview.agent.approvals.find(a=>a.taskId===replyTask));
  Object.assign(heldApproval,{taskId:picked.taskId,chatId:picked.chatId,approvalId:'held-approval',incoming:heldIncoming,
    informationVersion:picked.informationVersion,expiresAtMs:clock+600000,reason:'请核对并确认这条回复。'});
  Object.assign(heldApproval.arguments,{chatId:picked.chatId,parentMessageId:'om_held',sourceDocumentIds:[],text:'方便把现在看到的提示发给我吗？'});
  prepared.agent.approvals.push(heldApproval);
  await page.evaluate(s=>globalThis.pushState(s),prepared);
  assert.equal(await inline.inputValue(),heldApproval.arguments.text);
  await dock.getByRole('button',{name:'确认发送'}).waitFor();
  assert.deepEqual(await dock.locator('.draft-actions button').allInnerTexts(),['这次我回复','无需回复','按要求改写','确认发送']);
  assert.match(await dock.innerText(),/合并回复 2 条消息/);
  assert.equal(sends.length,1);
  await page.screenshot({path:join(work,'owner-draft-ready.png'),animations:'disabled'});
  // Resuming in settings has no selected turn. First draft is still opt-in.
  heldTask.reason='本人正在会话中，请核对这条新来信。';
  heldTask.source.messageIds=['om_held'];
  heldPolicy.draftOnly=true;
  heldPolicy.takenOver=heldChat.takenOver=false;
  heldPolicy.autoUntil=null;
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await button('起草回复').waitFor();
  assert.ok(await button('起草回复').isEnabled());
  assert.equal(await dock.locator('textarea,.directions').count(),0);
  assert.doesNotMatch(await dock.innerText(),/本人正在|暂停|重新起草/);
  await page.screenshot({path:join(work,'first-draft.png'),animations:'disabled'});
  await click('补充要点');
  await noteEditor.fill('请对方说明看到的提示');
  assert.ok(await button('起草回复').isEnabled());
  assert.match(await foot.innerText(),/补充要点/);
  await click('取消补充');
  assert.equal(await noteEditor.count(),0);
  heldTask.ownerReview='declined';
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await button('重新起草').waitFor();
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  heldTask.ownerReview='draft_failed';
  heldTask.reason='未生成回复。来信已保留，可重新起草。';
  await page.evaluate(s=>globalThis.pushState(s),heldView);
  await button('重试起草').waitFor();
  assert.ok(await button('重试起草').isEnabled());
  assert.equal(await noteEditor.count(),0);
  assert.equal(await chat('林悦').locator('.tag').innerText(),'起草未完成');
  assert.equal(commands.filter(c=>c==='tasks.inbox'||c==='agent.takeover').length,writesBeforeHold+1);
  assert.equal(modelRequests.length,8);
  // Completing the suggestion can put a live send button under the pointer.
  // The second click of the same gesture must not approve that other reply.
  const beforePaired=commands.filter(c=>c==='tasks.inbox').length;
  const paired=structuredClone(prepared);
  paired.agent.tasks.push({...picked,taskId:'quick-before-draft',businessKey:'inbox:quick-before-draft',
    source:{type:'message',messageIds:['om_card']},status:'waiting_owner',question:undefined,ownerReview:'skip',
    pendingCalls:[],hasPendingCalls:false,pauseSource:undefined,informationVersion:7,incoming:'项目通知',updatedAtMs:picked.updatedAtMs-1});
  await page.evaluate(s=>globalThis.pushState(s),paired);
  await issues.click();
  await page.getByRole('option').filter({hasText:'项目通知'}).click();
  const approvalCount=()=>commands.filter(c=>c==='approvals.decide').length;
  const beforeDoubleClick=approvalCount();
  await click('确认无需回复');
  const sendAfterDismiss=dock.getByRole('button',{name:'确认发送',exact:true});
  await sendAfterDismiss.waitFor();
  assert.ok(await sendAfterDismiss.isEnabled());
  assert.equal(await sendAfterDismiss.evaluate(el=>el.dispatchEvent(
    new MouseEvent('click',{bubbles:true,cancelable:true,detail:2}))),false);
  assert.equal(approvalCount(),beforeDoubleClick);
  assert.equal(commands.filter(c=>c==='tasks.inbox').length,beforePaired+1);
  assert.equal(modelRequests.length,8);
  assert.equal(sends.length,1);
  heldIncoming='';
  // Model suggestions come from the native service. Exercise its projection
  // separately from the legacy question-only fixture used in the next step.
  const suggested=structuredClone(nativeView(service.snapshot()));
  const directions=['先核对日程，再确认周二上午或周三下午','请对方补充具体时段和会议时长','如果时间都不合适，先用文档异步沟通'];
  suggested.agent.tasks.find(t=>t.source.messageIds.includes('om_decide')).suggestions=directions;
  await page.setViewportSize({width:960,height:700});
  await page.evaluate(s=>globalThis.pushState(s),suggested);
  const choicesBox=page.getByRole('group',{name:'建议方向'});
  await button(directions[0]).waitFor();
  assert.equal(await choicesBox.locator('[aria-pressed=true]').count(),0);
  assert.deepEqual(await choicesBox.getByRole('button').allInnerTexts(),[...directions,'其他']);
  assert.ok(await choicesBox.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  assert.ok(await button('其他').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
  const visibleSource=()=>page.waitForFunction(()=>{
    const current=document.querySelector('.history .msg.current');
    return current && current.getBoundingClientRect().bottom <= current.parentElement.getBoundingClientRect().bottom+1;
  },null,{timeout:3000});
  await visibleSource();
  await page.screenshot({path:join(work,'directions-compact.png'),animations:'disabled'});
  await click('其他');
  assert.ok(await button('起草回复').isDisabled());
  assert.ok(await button('起草回复').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
  await click('其他');
  await click('转为任务');
  await trackName.fill('核对日程并安排会议');
  await visibleSource();
  await page.screenshot({path:join(work,'task-from-decision.png'),animations:'disabled'});
  const threadHistory=page.locator('.vc-thread .history');
  await threadHistory.evaluate(el=>{el.scrollTop=0});
  await page.waitForFunction(()=>document.querySelector('.vc-thread .history').scrollTop===0);
  await click('取消');
  await choicesBox.waitFor();
  assert.equal(await threadHistory.evaluate(el=>el.scrollTop),0);
  await threadHistory.evaluate(el=>{el.scrollTop=el.scrollHeight});
  // The same owner input flow must never select an answer for a missing fact.
  const missingFact=structuredClone(suggested);
  const factTask=missingFact.agent.tasks.find(t=>t.source.messageIds.includes('om_decide'));
  Object.assign(factTask,{taskId:'missing-fact',questionKind:'fact',question:'你去税务了吗？',incoming:'你是不是去税务了',
    suggestions:['去了','没去'],informationVersion:factTask.informationVersion+1});
  await page.evaluate(s=>globalThis.pushState(s),missingFact);
  const factsBox=page.getByRole('group',{name:'实际情况'});
  await factsBox.waitFor();
  assert.deepEqual(await factsBox.getByRole('button').allInnerTexts(),['去了','没去','其他']);
  assert.equal(await factsBox.locator('[aria-pressed]').count(),0);
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  const approvalsBeforeFact=approvalCount();
  await click('其他');
  const longNote=await changeNote('前面的人还很多。\n我刚取了号。\n还有十个人。\n估计得等一会儿。\n办完再联系你。',4);
  assert.ok(longNote.scrollable);
  assert.ok(await noteEditor.evaluate(el=>{el.scrollTop=el.scrollHeight;return el.scrollTop>0}));
  await changeNote('在排队',1);
  await click('其他');
  await click('没去');
  await factsBox.waitFor({state:'hidden'});
  assert.deepEqual(factAnswers,[{taskId:'missing-fact',version:factTask.informationVersion,action:'answer',note:'没去'}]);
  factTask.informationVersion++;
  await page.evaluate(s=>globalThis.pushState(s),missingFact);
  await factsBox.waitFor();
  await page.setViewportSize({width:1248,height:900});
  await nav('概览');
  await page.getByText('待你补充',{exact:true}).first().waitFor();
  await page.screenshot({path:join(work,'owner-fact-overview.png'),animations:'disabled'});
  await click('补充信息');
  await dialog.getByText('你去税务了吗？',{exact:true}).waitFor();
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  await page.screenshot({path:join(work,'owner-fact-question.png'),animations:'disabled'});
  await click('其他');
  assert.ok(await noteEditor.evaluate(el=>el===document.activeElement));
  assert.equal(await noteEditor.inputValue(),'');
  assert.equal(await noteEditor.getAttribute('placeholder'),'填写实际情况');
  await noteEditor.fill('   ');
  assert.ok(await button('起草回复').isDisabled());
  await changeNote('我还在路上。\n预计十分钟后到。\n办好后我会告诉你。',3);
  await screenshot('owner-fact-three-lines');
  await changeNote(' 我还在路上 ',1);
  assert.ok(await button('起草回复').isEnabled());
  assert.equal(factAnswers.length,1);
  await screenshot('owner-fact-other');
  const layout=await noteEditor.evaluate(el=>{
    const box=el.getBoundingClientRect(),style=getComputedStyle(el);
    return {height:box.height,lineHeight:style.lineHeight,margin:parseFloat(style.marginBottom),
      gap:el.nextElementSibling.getBoundingClientRect().top-box.bottom};
  });
  assert.ok(Math.abs(layout.gap-layout.margin)<1);
  writeFileSync(join(work,'owner-fact-layout.json'),JSON.stringify(layout));
  await click('起草回复');
  await dialog.waitFor({state:'hidden'});
  assert.equal(factAnswers.length,2);
  assert.deepEqual(factAnswers[1],{taskId:'missing-fact',version:factTask.informationVersion,action:'answer',note:'我还在路上'});
  assert.equal(approvalCount(),approvalsBeforeFact);
  assert.equal(sends.length,1);assert.equal(modelRequests.length,8);
  await nav('会话');
  assert.equal(await noteEditor.inputValue(),'');
  await nav('概览');await click('处理来信');
  assert.equal(await button('周三下午').count(),0);
  assert.ok(await button('起草回复').isDisabled());
  await noteEditor.fill('周三下午');
  assert.ok(await button('起草回复').isEnabled());
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await nav('会话');await click('待处理');assert.equal(await page.getByRole('textbox',{name:'补充信息'}).inputValue(),'周三下午');
  assert.equal(sends.length,1);assert.equal(modelRequests.length,8);
  await noteEditor.clear();
  const selectedDirection='选周三下午，礼貌地确认时间';
  suggested.agent.tasks.find(t=>t.source.messageIds.includes('om_decide')).suggestions=['选周二上午',selectedDirection,'其他'];
  await page.evaluate(s=>globalThis.pushState(s),suggested);
  await nav('概览');await click('处理来信');
  assert.deepEqual(await choicesBox.getByRole('button').allInnerTexts(),['选周二上午',selectedDirection,'其他']);
  assert.equal(await noteEditor.count(),0);
  assert.equal(await button('起草回复').count(),0);
  await screenshot('owner-decision-choices');
  const beforeDirection=commands.filter(c=>c==='tasks.inbox').length;
  const approvalsBeforeDirection=approvalCount();
  await click('其他');
  assert.equal(await noteEditor.inputValue(),'');
  await changeNote('周二上午有会。\n优先考虑周三下午。\n确认时间后再发邀请。',3);
  await screenshot('owner-decision-three-lines');
  await click('其他');
  await click('其他');
  assert.ok(await noteEditor.evaluate(el=>el.clientHeight>=3*parseFloat(getComputedStyle(el).lineHeight)));
  await page.emulateMedia({reducedMotion:'reduce'});
  await changeNote('我先看看日程',1,false);
  await changeNote('先确认会议安排。'.repeat(30),4,false);
  await changeNote('我先看看日程',1,false);
  await page.emulateMedia({reducedMotion:'no-preference'});
  assert.ok(await button('起草回复').isEnabled());
  await screenshot('owner-decision-other');
  await click('其他');
  assert.equal(commands.filter(c=>c==='tasks.inbox').length,beforeDirection);
  await click(selectedDirection);
  await until(()=>modelRequests.length===9);
  assert.equal(commands.filter(c=>c==='tasks.inbox').length,beforeDirection+1);
  assert.equal(JSON.parse(modelRequests[8].messages[1].content).ownerNote,selectedDirection);
  assert.equal(sends.length,1);
  await dialog.getByRole('status').filter({hasText:/^正在生成草稿。$/}).waitFor();
  assert.equal(await page.locator('.vo .inbox .con').count(),1);
  assert.equal(await dialog.getByRole('button',{name:'确认发送'}).count(),0);
  await screenshot('overview-drafting');
  draftDelay.resolve();
  await inline.waitFor();assert.equal(await inline.inputValue(),'周三下午方便。');
  assert.ok(await dialog.isVisible());
  const sendAfterDirection=dialog.getByRole('button',{name:'确认发送',exact:true});
  assert.ok(await sendAfterDirection.isEnabled());
  assert.equal(await sendAfterDirection.evaluate(el=>el.dispatchEvent(
    new MouseEvent('click',{bubbles:true,cancelable:true,detail:2}))),false);
  assert.equal(approvalCount(),approvalsBeforeDirection);
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await nav('会话');await click('待处理');
  await inline.waitFor();
  assert.equal(sends.length,1);assert.equal(modelRequests.length,9);
  const oldApproval = service.snapshot().agent.approvals.find(a=>a.status==='pending');
  assert.ok(oldApproval);
  await click('重新起草');
  await until(()=>modelRequests.length===10);
  await page.locator('.dock [role=status]').filter({hasText:/^正在生成草稿。$/}).waitFor();
  assert.equal(await pendingBadge.innerText(),'1');
  assert.equal(await chat('林悦').locator('.tag').innerText(),'正在生成草稿');
  assert.ok((await chat('林悦').innerText()).includes('周二上午和周三下午'));
  assert.equal(await button('确认发送').count(),0);
  assert.equal(sends.length,1);
  await page.screenshot({path:join(work,'conversation-drafting.png'),animations:'disabled'});
  redraftDelay.resolve();
  await inline.waitFor();
  assert.equal(await inline.inputValue(),'周三下午我有空。');
  assert.ok(modelRequests[9].messages[1].content.includes('周三下午'));
  assert.equal(sends.length,1);
  assert.ok(!service.snapshot().agent.approvals.some(a=>a.approvalId===oldApproval.approvalId&&a.status==='pending'));
  await click('这次我回复');await inline.waitFor({state:'hidden'});
  await click('待处理');
  assert.deepEqual(await displayedNames(),['林悦','产品讨论群']);
  await click('已处理');
  assert.equal(await chat('林悦').count(),1);
  await chat('林悦').click();
  const turns = service.snapshot().agent.tasks.filter(t=>t.chatId==='oc_fixture'&&t.businessKey.startsWith('inbox:')&&['cancelled','completed','paused'].includes(t.status));
  assert.ok(turns.length>=2);
  await search.fill('林悦');
  assert.equal(await chat('林悦').count(),1);
  assert.equal(await inline.count(),0);
  assert.equal(await page.locator('.askbox').count(),0);
  assert.equal(await button('清理全部').count(),0);
  await click(turns.length+' 条处理记录');
  assert.equal(await dialog.locator('.vc-records button').count(),turns.length);
  await screenshot('handled-history');
  await dialog.locator('.vc-records button').last().click();
  await dialog.waitFor({state:'hidden'});
  await page.locator('.history .msg.current').getByText('预计什么时候交付？',{exact:true}).waitFor();
  await search.fill('');
  await page.screenshot({path:join(work,'handled.png')});
  const beforeClose=service.snapshot().data;
  await click('关闭会话');
  await page.locator('.vc-undo').waitFor();
  assert.equal(await chat('林悦').count(),0);
  await click('撤销');await chat('林悦').waitFor();await chat('林悦').click();
  assert.deepEqual(service.snapshot().data,beforeClose);
  const workBefore=service.snapshot().data.workCount;
  await click('加入任务');await dialog.getByRole('textbox',{name:'任务名称'}).fill('安排访谈');
  await click('加入');await dialog.waitFor({state:'hidden'});assert.equal(service.snapshot().data.workCount,workBefore+1);
  await nav('任务');await page.locator('.vs-task-choice').filter({hasText:'安排访谈'}).waitFor();
  await nav('会话');await click('待处理');
  assert.deepEqual(await displayedNames(),['产品讨论群'],'explicitly reading the latest handled turn also dismisses the message');
  await page.emulateMedia({reducedMotion:'reduce'});
  await chat('产品讨论群').click();
  await activityBadge.waitFor({state:'hidden'});
  await chat('产品讨论群').locator('.unread-badge').waitFor({state:'detached'});
  assert.deepEqual(await displayedNames(),['产品讨论群']);
  assert.equal(await page.locator('.vc-thread h2').innerText(),'产品讨论群');
  await click('会话设置');await dialog.waitFor();
  assert.equal(await dialog.evaluate(el=>el.getAnimations({subtree:true}).length),0);
  await click('单独设置');await click('仅收集');await save();
  const groupPolicy = () => service.snapshot().agent.policies.find(p=>p.chatId==='oc_group');
  assert.equal(groupPolicy().revoked,true);
  assert.ok(service.snapshot().readGrants.some(g=>g.scope==='global' && g.decision==='allowed' && g.chatIds.includes('oc_group')));
  await click('待处理'); // Leave the reader so the next group message stays unread.
  await chat('产品讨论群').waitFor({state:'detached'});
  assert.deepEqual(await displayedNames(),[]);
  await page.emulateMedia({reducedMotion:'no-preference'});
  clock+=33000;
  messages.push({...syntheticMessage({id:'om_collect_only',chatId:'oc_group',atMs:clock-1200,text:'仅收集测试'}),mentionOpenIds:[openId]});
  await cycle();await cycle();
  assert.ok(service.store().listMessages('oc_group').some(m=>m.messageId==='om_collect_only'));
  assert.equal(modelRequests.length,10);assert.equal(sends.length,1);
  await chat('产品讨论群').getByText(/仅收集测试/).waitFor();
  assert.deepEqual(await displayedNames(),['产品讨论群']);
  await page.screenshot({path:join(work,'mixed.png')});
  await chat('产品讨论群').click();
  await activityBadge.waitFor({state:'hidden'});
  await chat('产品讨论群').locator('.unread-badge').waitFor({state:'detached'});
  assert.deepEqual(await displayedNames(),['产品讨论群']);
  assert.equal(await chat('产品讨论群').getAttribute('aria-pressed'),'true');
  await click('会话设置');await click('跟随全局');await save();
  assert.ok(groupPolicy().draftOnly && groupPolicy().inherited && !groupPolicy().revoked);
  await service.agent.settle();await events;
  assert.equal(modelRequests.length,10,'restoring defaults cannot reprocess messages from collect-only mode');
  assert.equal(sends.length,1);
  await nav('概览');await page.locator('.vo .todo').click();
  await dialog.getByRole('button',{name:'标记完成'}).click();await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.overview.openCount,0);
  // A muted group can be explicitly observed without becoming a reply trigger.
  groupMuted=true;
  await nav('会话');await click('关注');
  const addGroup=button('添加关注群');
  await addGroup.waitFor();
  assert.equal(await page.getByRole('button',{name:/添加关注群|^添加群$|选择关注群/}).count(),1);
  assert.ok(await addGroup.evaluate(el=>{
    const rail=el.closest('.vc-list').getBoundingClientRect(),box=el.getBoundingClientRect();
    return box.height>=36 && box.width>=rail.width*.8 && box.bottom<=rail.bottom && box.top>rail.top+rail.height*.75
      && getComputedStyle(el).backgroundColor!==getComputedStyle(el.closest('.vc-list')).backgroundColor;
  }));
  await page.screenshot({path:join(work,'focus-empty.png'),animations:'disabled'});
  await addGroup.click();
  const groupPicker=dialog.getByRole('combobox',{name:'关注群',exact:true});
  const durationPicker=dialog.getByRole('combobox',{name:'关注期限',exact:true});
  const advancedFocus=dialog.getByRole('button',{name:'更多设置',exact:true});
  assert.equal(await dialog.locator('select').count(),0);
  assert.equal(await dialog.getByLabel('我的职责',{exact:true}).count(),0);
  assert.ok(await button('保存关注').isDisabled());
  const focusInstruction=dialog.getByLabel('关注要求',{exact:true});
  await focusInstruction.fill('关注上线延期和重大风险');
  await groupPicker.click();
  const groupSearch=dialog.getByRole('textbox',{name:'搜索群聊'});
  await groupSearch.fill('没有这个群');
  await dialog.getByText('没有匹配结果').waitFor();
  await groupSearch.fill('产品');
  assert.equal(await dialog.getByRole('option').count(),1);
  await screenshot('focus-groups');
  await groupSearch.press('Enter');
  assert.equal(await groupPicker.innerText(),'产品讨论群');
  // The frozen JS backend predates independent reply ownership. Supply the
  // Rust snapshot shape here, and exercise the actual save in the core tests.
  const showOwnerReplies=async(timed=false)=>{
    // Give the simulated policy change its own revision. A pending snapshot
    // from the previous read must not overwrite it with the same revision.
    await events;
    service.bump();
    const view=structuredClone(nativeView(service.snapshot()));
    Object.assign(view.agent.policies.find(p=>p.chatId==='oc_group'),{takenOver:true,autoUntil:timed?clock+1800000:null});
    view.chats.find(c=>c.chatId==='oc_group').takenOver=true;
    await page.evaluate(s=>globalThis.pushState(s),view);
  };
  await showOwnerReplies();
  await dialog.getByText(/你来回复，青雀继续关注/).waitFor();
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.doesNotMatch(await dialog.innerText(),/允许将该群|必要上下文|可能消耗额度|关键词/);
  assert.ok(await button('保存关注').isEnabled());
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  assert.equal(await focusInstruction.inputValue(),'关注上线延期和重大风险');
  assert.equal(await durationPicker.innerText(),'持续关注');
  await durationPicker.click();await page.keyboard.press('Escape');
  await dialog.waitFor();
  assert.equal(await durationPicker.getAttribute('aria-expanded'),'false');
  await durationPicker.click();await dialog.getByRole('option',{name:'指定截止时间'}).click();
  await dialog.getByLabel('截止时间',{exact:true}).fill('2001-01-01T08:00');
  await dialog.getByText('请选择未来的截止时间。').waitFor();
  assert.ok(await button('保存关注').isDisabled());
  await durationPicker.click();await dialog.getByRole('option',{name:'7 天'}).click();
  assert.equal(await dialog.getByLabel('截止时间',{exact:true}).count(),0);
  await screenshot('focus-basic');
  await advancedFocus.click();
  await dialog.getByLabel('我的职责',{exact:true}).fill('发布负责人');
  assert.equal(await dialog.getByRole('textbox').count(),2);
  assert.doesNotMatch(await dialog.innerText(),/关键词/);
  const linkGroups=dialog.getByRole('switch',{name:'查看其他群的相关消息'});
  const notifyUrgent=dialog.getByRole('switch',{name:'有紧急进展时通知我'});
  await dialog.getByText(/发布群和运维群.*INC-426.*两个群都开启后.*「相关群」.*另一群的原文.*不会转发消息/).waitFor();
  await dialog.getByText('青雀将事项标为「紧急」时，macOS 会提醒你。',{exact:true}).waitFor();
  assert.equal(await linkGroups.getAttribute('aria-checked'),'false');
  assert.equal(await notifyUrgent.getAttribute('aria-checked'),'false');
  await linkGroups.click();
  await notifyUrgent.click();
  await screenshot('focus-advanced');
  await notifyUrgent.click();
  await advancedFocus.click();
  assert.match(await advancedFocus.innerText(),/已填职责.*其他群的相关消息/);
  assert.doesNotMatch(await advancedFocus.innerText(),/紧急提醒|关键词/);
  assert.ok(await button('保存关注').isEnabled());
  await screenshot('focus-setup');await click('保存关注');await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.focus.rules.length,1);
  const savedFocus=service.snapshot().agent.focus.rules[0];
  assert.equal(savedFocus.role,'发布负责人');
  assert.equal(savedFocus.instruction,'关注上线延期和重大风险');
  assert.equal(savedFocus.link,true);
  assert.equal(savedFocus.notify,false);
  assert.ok(Math.abs(savedFocus.until-Date.now()-7*86400000)<5000);
  await click('关注设置');
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.ok(await button('保存关注').isEnabled());
  await advancedFocus.click();
  assert.equal(await linkGroups.getAttribute('aria-checked'),'true');
  await notifyUrgent.click();
  await click('保存关注');await dialog.waitFor({state:'hidden'});
  const editedFocus=service.snapshot().agent.focus.rules[0];
  assert.equal(editedFocus.notify,true);
  assert.equal(editedFocus.link,true);
  assert.equal(editedFocus.until,savedFocus.until);
  assert.equal(editedFocus.instruction,savedFocus.instruction);
  assert.equal(commands.filter(m=>m==='agent.focusSave').length,2);
  await events;
  service.bump();
  focusRecovery=focusRecoveryFixture(page,work,nativeView(service.snapshot()));
  await focusRecovery.check();
  focusRecovery=undefined;
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  assert.equal(modelRequests.length,10);
  clock+=33000;
  messages.push(syntheticMessage({id:'om_focus',chatId:'oc_group',atMs:clock-1200,text:'紧急 INC-120 窗口变化，验收未通过，发布可能延期。'}));
  await cycle();await cycle();await cycle();
  await page.getByText('上线窗口待重新确认',{exact:true}).waitFor();
  assert.equal(service.snapshot().chats.find(c=>c.chatId==='oc_group').muted,true);
  assert.equal(service.snapshot().agent.focus.count,1);
  assert.equal(modelRequests.length,11);assert.equal(sends.length,1);
  await showOwnerReplies();
  const ownerItem=page.locator('.focus-item');
  const moreFocus=ownerItem.getByRole('button',{name:'更多',exact:true});
  const focusMenu=page.getByRole('menu');
  const focusActions=ownerItem.locator('.focus-actions .handle');
  const focusLabels=()=>focusActions.locator(':scope > *').allTextContents();
  const trackFocus=focusActions.getByRole('button',{name:'继续关注',exact:true});
  await ownerItem.getByText('由你回复',{exact:true}).waitFor();
  assert.deepEqual(await focusLabels(),['标为知悉','继续关注','由你回复']);
  assert.ok(await trackFocus.isEnabled());
  assert.equal(await button('起草回复').count(),0);
  await moreFocus.click();
  assert.ok(await focusMenu.getByRole('menuitem',{name:'加入任务'}).isEnabled());
  assert.equal(await focusMenu.getByRole('menuitem',{name:'继续关注'}).count(),0);
  await page.screenshot({path:join(work,'focus-owner.png'),animations:'disabled'});
  await page.keyboard.press('Escape');
  await focusMenu.waitFor({state:'hidden'});
  // Reka restores focus to the trigger on the next task after menu unmount.
  await moreFocus.and(page.locator(':focus')).waitFor();
  assert.ok(await moreFocus.evaluate(el=>document.activeElement===el));
  await showOwnerReplies(true);
  await button('起草回复').waitFor();
  assert.equal(await ownerItem.getByText('由你回复',{exact:true}).count(),0);
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  await button('起草回复').waitFor();
  assert.equal(await page.getByRole('menuitemradio',{name:'有用',exact:true}).count(),0);
  await page.locator('.vs-notice-banner').waitFor({state:'hidden'});
  const reasons=ownerItem.locator('.focus-details');
  await reasons.getByText('需要发布负责人评估影响。').waitFor();
  assert.deepEqual(await reasons.locator('dt').allTextContents(),['关注原因','处理建议']);
  assert.deepEqual(await focusLabels(),['标为知悉','继续关注','起草回复']);
  await click('收起详情');
  await reasons.waitFor({state:'hidden'});
  await page.screenshot({path:join(work,'focus-feed.png')});
  await page.setViewportSize({width:960,height:700});
  assert.ok(await focusActions.evaluate(el=>{
    const [seen,track,draft]=Array.from(el.children,b=>b.getBoundingClientRect());
    return el.scrollWidth<=el.clientWidth+1 && seen.top===track.top && track.top===draft.top
      && seen.right<=track.left && track.right<=draft.left;
  }));
  await page.setViewportSize({width:1248,height:900});
  await click('展开详情');
  await reasons.getByText('确认新的上线时间。').waitFor();
  await page.screenshot({path:join(work,'focus-reasons.png')});
  await click('查看原文，共 1 条');
  await dialog.getByText(/INC-120 窗口变化/).waitFor();
  await dialog.locator('.focus-source-title').getByText('产品讨论群',{exact:true}).waitFor();
  assert.equal(await dialog.locator('.focus-sources article').count(),1);
  await dialog.getByRole('button',{name:'关闭'}).click();await dialog.waitFor({state:'hidden'});
  await moreFocus.click();
  const useful=focusMenu.getByRole('menuitemradio',{name:'有用',exact:true});
  await useful.click();
  await focusMenu.waitFor({state:'hidden'});
  await page.getByText('反馈将用于该群后续分析。',{exact:true}).waitFor();
  await moreFocus.click();
  await focusMenu.getByRole('menuitemradio',{name:'有用',checked:true}).waitFor();
  await page.keyboard.press('Escape');
  await focusMenu.waitFor({state:'hidden'});
  await trackFocus.click();
  await page.getByText('跟踪中',{exact:true}).waitFor();
  await ownerItem.getByText('已知悉',{exact:true}).waitFor();
  assert.deepEqual(await focusLabels(),['已知悉','停止跟踪','起草回复']);
  const digestPicker=page.getByRole('combobox',{name:'查看每日简报'});
  await digestPicker.click();await page.getByRole('listbox',{name:'查看每日简报'}).getByRole('option').nth(1).click();
  await page.getByText('每日简报 · 当天各事项的最新进展').waitFor();
  await ownerItem.getByRole('button',{name:'查看原文，共 1 条'}).waitFor();
  assert.equal(await moreFocus.count(),0);
  assert.equal(await focusActions.count(),0);
  assert.equal(await button('标为知悉').count(),0);
  assert.equal(await button('起草回复').count(),0);
  await digestPicker.click();await page.getByRole('option',{name:'动态与每日简报'}).click();
  await click('起草回复');await inline.waitFor();
  assert.equal(await inline.inputValue(),'我先核实影响范围。');
  assert.equal(sends.length,1);
  await click('关注');
  await button('查看待处理').waitFor();
  assert.equal(await button('起草回复').count(),0);
  assert.deepEqual(await focusLabels(),['已知悉','停止跟踪','查看待处理']);
  await focusActions.getByRole('button',{name:'停止跟踪',exact:true}).click();
  await trackFocus.waitFor();
  assert.deepEqual(await focusLabels(),['已知悉','继续关注','查看待处理']);
  await click('查看待处理');
  assert.equal(await inline.inputValue(),'我先核实影响范围。');
  assert.equal(modelRequests.length,12);
  await click('关注');await click('关注设置');
  assert.equal(await groupPicker.count(),0);
  await dialog.getByText('产品讨论群',{exact:true}).waitFor();
  assert.ok(await button('保存关注').isEnabled());
  await advancedFocus.click();
  assert.equal(await dialog.getByLabel('我的职责',{exact:true}).inputValue(),'发布负责人');
  assert.equal(await linkGroups.getAttribute('aria-checked'),'true');
  assert.equal(await notifyUrgent.getAttribute('aria-checked'),'true');
  await page.setViewportSize({width:960,height:700});await page.emulateMedia({colorScheme:'dark'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='dark');
  await showOwnerReplies();
  await dialog.getByText(/你来回复，青雀继续关注/).waitFor();
  await screenshot('focus-compact-dark');
  assert.ok(await dialog.locator('.focus-notice').evaluate(el=>el.getBoundingClientRect().bottom<=el.parentElement.getBoundingClientRect().bottom));
  await page.evaluate(s=>globalThis.pushState(s),nativeView(service.snapshot()));
  const footerInView=()=>button('保存关注').evaluate(el=>{
    const area=el.closest('[role=dialog]').getBoundingClientRect(),box=el.getBoundingClientRect();
    return box.top>=area.top && box.bottom<=Math.min(area.bottom,innerHeight);
  });
  assert.ok(await footerInView());
  await focusInstruction.fill('持续跟踪'.repeat(100));
  await focusInstruction.evaluate(el=>{el.style.height='380px';});
  assert.ok(await footerInView());
  assert.equal(await dialog.getByRole('checkbox').count(),0);
  assert.ok(await button('保存关注').isEnabled());
  assert.ok(await footerInView());
  await page.emulateMedia({colorScheme:'light'});await page.setViewportSize({width:1248,height:900});
  await click('取消关注');await click('确认取消关注');
  await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.focus.rules.length,0);
  assert.equal(service.agent.focus.timer,null);
  assert.equal(service.snapshot().agent.approvals.filter(a=>a.status==='pending').length,0);
  await nav('概览');
  await revokeInbox();
  assert.equal(service.globalRead(),null);assert.deepEqual(faults, []);
  // Even with an unrelated full page of newer tasks, the older handled
  // conversations and their per-turn detail remain accessible.
  for(let n=0;n<52;n++)service.agent.storage.saveTask({...turns[0],taskId:'archive-'+n,
    chatId:'oc_archive_'+n,businessKey:'inbox:archive-'+n,status:'completed',updatedAtMs:clock-86_400_000-n,
    incoming:'历史会话 '+(100+n)});
  for(let n=0;n<101;n++)service.agent.storage.saveTask({...turns[0],taskId:'work-'+n,
    localOnly:true,status:'completed',businessKey:'local:work-'+n});
  service.changed();await events;
  assert.ok(service.snapshot().agent.tasks.every(t=>t.localOnly));
  await nav('会话');await click('已处理');
  await chat('林悦').waitFor();
  assert.equal(await chat('林悦').count(),1);
  await chat('林悦').click();
  await click(turns.length+' 条处理记录');
  assert.equal(await dialog.locator('.vc-records button').count(),turns.length);
  await dialog.getByRole('button',{name:'关闭'}).click();await dialog.waitFor({state:'hidden'});
  assert.equal(commands.filter(m=>m==='tasks.list').length,2);
  await click('显示更多');
  const locationOfChat = () => page.locator('.vc-rows').evaluate(list => {
    const row=list.querySelector('.chosen');
    return [list.scrollTop,row?.getBoundingClientRect().top,row?.querySelector('.row-summary')?.textContent];
  });
  await chat('历史会话 143').evaluate(row=>row.scrollIntoView({block:'center'}));
  await chat('历史会话 143').click();
  const [scroll,top]=await locationOfChat();
  assert.ok(scroll>2000);
  await click('关闭会话');
  await chat('历史会话 143').waitFor({state:'detached'});
  assert.deepEqual(await locationOfChat(),[scroll,top,'历史会话 144']);
  await click('撤销');
  await chat('历史会话 143').waitFor();
  assert.deepEqual(await locationOfChat(),[scroll,top,'历史会话 143']);
  // A diagonal trackpad gesture can cross into the next row. It still
  // belongs to the first row and must not close or select either on its own.
  const handledBefore=commands.filter(m=>m==='tasks.handled').length;
  const swiped=page.locator('[data-swipe-key="oc_archive_44"]');
  assert.ok(await swiped.evaluate(row=>{
    const start=row.querySelector('[data-swipe-handle]');
    const next=row.nextElementSibling.querySelector('[data-swipe-handle]');
    return [[start,12,4],[next,23,10],[next,32,8],[next,0,6]].every(([target,deltaX,deltaY])=>
      !target.dispatchEvent(new WheelEvent('wheel',{deltaX,deltaY,bubbles:true,cancelable:true})));
  }));
  await page.locator('[data-swipe-key="oc_archive_44"][data-swipe-state=open]').waitFor();
  assert.equal(commands.filter(m=>m==='tasks.handled').length,handledBefore);
  assert.deepEqual(await locationOfChat(),[scroll,top,'历史会话 143']);
  // Use the visible button at its current coordinates. Locator.click retries
  // during the width transition can scroll the row before pointerdown.
  const actionPoint=await swiped.locator('[data-swipe-action]').evaluate(button=>{
    const rect=button.getBoundingClientRect(), x=rect.x+rect.width/2, y=rect.y+rect.height/2;
    return button.contains(document.elementFromPoint(x,y)) ? {x,y} : null;
  });
  assert.ok(actionPoint,'the open tray must already be clickable without scrolling');
  await page.mouse.click(actionPoint.x,actionPoint.y);
  await swiped.waitFor({state:'detached'});
  assert.equal(await chat('历史会话 145').count(),1);
  assert.deepEqual(await locationOfChat(),[scroll,top,'历史会话 143']);
  await click('撤销');
  await swiped.waitFor();
  assert.deepEqual(await locationOfChat(),[scroll,top,'历史会话 143']);
  // Navigation while the close is pending also takes priority over undo.
  handledDelay=deferred();
  await click('关闭会话');
  await chat('历史会话 142').click();
  const userPosition=await locationOfChat();
  handledDelay.resolve();handledDelay=undefined;
  await chat('历史会话 143').waitFor({state:'detached'});
  await click('撤销');
  await chat('历史会话 143').waitFor();
  assert.deepEqual(await locationOfChat(),userPosition);
  await chat('历史会话 143').click();
  // Browsing elsewhere in the list does not change the chat in the detail pane.
  await page.locator('.vc-rows').evaluate(list=>{list.scrollTop=400;});
  await click('关闭会话');
  await chat('历史会话 143').waitFor({state:'detached'});
  assert.equal((await locationOfChat())[0],400);
  await click('撤销');
  await chat('历史会话 143').waitFor();
  assert.equal((await locationOfChat())[0],400);
  await chat('历史会话 151').click();
  await click('关闭会话');
  await chat('历史会话 151').waitFor({state:'detached'});
  assert.equal((await locationOfChat())[2],'历史会话 150');
  await click('撤销');
  await chat('历史会话 151').waitFor();
  assert.equal((await locationOfChat())[2],'历史会话 151');
  assert.equal(commands.filter(m=>m==='tasks.list').length,2,'close and undo reuse the loaded archive');
  await chat('林悦').click();
  await click('清理全部');
  await dialog.getByText(/聊天消息、处理记录和待处理事项都会保留/).waitFor();
  await screenshot('clear-handled');
  await dialog.getByRole('button',{name:'取消'}).click();await dialog.waitFor({state:'hidden'});
  assert.equal(await chat('林悦').count(),1);
  await click('清理全部');
  await dialog.getByRole('button',{name:'清理全部'}).click();await dialog.waitFor({state:'hidden'});
  await page.locator('.vc-undo').waitFor();
  await page.getByText('暂无处理记录',{exact:true}).first().waitFor();
  assert.equal(await button('已处理').getAttribute('title'),null);
  assert.equal(await page.getByText(/已回复、.*按会话汇总/).count(),0);
  assert.equal(await page.getByRole('button',{name:/^查看(新动态|待处理)$/}).count(),0);
  await page.screenshot({path:join(work,'handled-empty.png'),animations:'disabled'});
  assert.equal(await chat('林悦').count(),0);
  await click('撤销');await chat('林悦').waitFor();
  assert.equal(await chat('林悦').count(),1);
  assert.equal(sends.length,1);
  // Uneven data, long content, and a category on the second IPC page.
  const sample=service.agent.storage.memories(service.activeKey)[0];
  const examples=['测试还没结束时，先说明进度，约好几点给答复。等测试通过后，再承诺交付时间。',
    '遇到偶发的白屏问题，先收集机型、系统版本和操作录屏，尽量在相同环境下复现。'];
  for (const category of ['experience','habit','style']) {
    for (let i=0;i<3;i++) service.agent.storage.saveMemory({...sample,category,memoryId:category+'-'+i,text:'记忆样例 '+(i+1)});
  }
  service.agent.storage.saveMemory({...sample,...legacyRule});
  service.agent.storage.saveMemory({...sample,...legacyRule,memoryId:'experience-1',text:'旧版审批办法。',verification:'invalidated'});
  for(let i=0;i<103;i++){
    service.agent.storage.saveMemory({...sample,category:'knowledge',memoryId:'m-'+i,text:i===102?'测试非常长的条目'.repeat(55):'知识记录 '+i});
    const category=i===102?'habit':i===1?'knowledge':'experience';
    service.agent.storage.saveProposal({...sample,pending:true,category,memoryId:'p-'+i,
      chatId:i===1?'oc_group':'oc_fixture',updatedAtMs:summaryTime,text:examples[i]??'建议 '+i});
  }
  service.changed();await events;await nav('记忆');
  await page.getByRole('button',{name:'知识库待确认 102'}).waitFor();
  assert.equal(await badge(preferences).locator('b').innerText(),'1');
  // One library note and two preferences were confirmed earlier.
  await library.locator('.memrow').nth(106).waitFor({state:'attached'});
  assert.equal(await library.locator('header small').innerText(),'107');
  assert.equal(await preferences.locator('header small').innerText(),'8');
  const assertSaved=async(card,count)=>{
    assert.equal(await card.locator('.memrow').count(),count);
    assert.equal(await card.locator('.memory-filters,.memrow .memory-tag').count(),0);
    assert.equal(await card.getByRole('button',{name:/^(全部|业务知识|处理经验|做事习惯|交流风格)$/}).count(),0);
    if(count>2)assert.equal(await card.locator('.expand').innerText(),'展开');
    else assert.equal(await card.locator('.expand').count(),0);
  };
  await assertSaved(library,107);
  await assertSaved(preferences,8);
  await memorySearch.fill('个人偏好');
  await assertSaved(library,0);
  await assertSaved(preferences,8);
  await memorySearch.fill('知识库');
  await assertSaved(library,107);
  await assertSaved(preferences,0);
  assert.equal(await library.locator('header small').innerText(),'107');
  assert.equal(await preferences.locator('header small').innerText(),'8');
  assert.equal(await badge(library).locator('b').innerText(),'102');
  assert.equal(await badge(preferences).locator('b').innerText(),'1');
  await memorySearch.fill('知识记录');
  await assertSaved(library,102);
  const geometry=await dimensions();
  assert.equal(geometry.length,2);
  assert.deepEqual(geometry[0],geometry[1]);
  assert.ok(await library.locator('.saved-notes').evaluate(el=>{el.scrollTop=300;return el.scrollTop>0}));
  assert.ok(!sourceReads.some(id=>id.startsWith('p-')),'listing proposals must not fetch every excerpt');
  // Saved-list searches never filter the review queue, including older rows.
  await badge(library).click();
  const excerpt=proposals.locator('.excerpt');
  await excerpt.getByText('今天能把测试包发给客户吗？').waitFor();
  assert.equal(sourceReads.at(-1),'p-0');
  assert.equal(await proposals.locator('.source b').innerText(),'与林悦的对话');
  assert.equal(await proposals.locator('time').innerText(),'12 月 21 日 15:42');
  assert.equal(await proposals.locator('.summarytitle b').innerText(),'知识库');
  assert.equal(await proposals.locator('.learning-note').innerText(),examples[0]);
  await library.screenshot({path:join(work,'review-card.png'),animations:'disabled'});
  await excerpt.click();
  await dialog.getByText(/总结于 .*12 月 21 日 22:00/).waitFor();
  await dialog.getByText(/支付回归还没跑完/).waitFor();
  assert.equal(await dialog.evaluate(el=>el.closest('.memory .group')===null),true,'evidence must remain above both memory columns');
  assert.equal(await dialog.locator('.memory-evidence li').count(),2);
  await dialog.screenshot({path:join(work,'review-source.png'),animations:'disabled'});
  await dialog.getByRole('button',{name:'关闭'}).click();
  await click('下一条');
  await excerpt.getByText('周航').waitFor();
  await proposals.locator('.source .vc-avatar.is-group').waitFor();
  assert.equal(await proposals.locator('.source b').innerText(),'产品讨论群');
  assert.equal(await proposals.locator('.summarytitle b').innerText(),'知识库');
  assert.equal(await proposals.locator('.learning-note').innerText(),examples[1]);
  assert.deepEqual(await dimensions(),geometry);
  await library.screenshot({path:join(work,'review-group.png'),animations:'disabled'});
  await proposals.getByRole('button',{name:'查看 3 条依据'}).click();
  await dialog.getByText('另有 1 条依据暂不可用。').waitFor();
  const evidence=dialog.locator('.memory-evidence li');
  assert.equal(await evidence.count(),3);
  await evidence.first().getByText('图片').waitFor();
  await evidence.nth(1).getByText('本人回复').waitFor();
  await evidence.last().getByText('资料已补充，等待复测。').waitFor();
  await dialog.getByRole('button',{name:'关闭'}).click();
  await click('下一条');
  await proposals.getByText('原消息已清理，无法核对对话时间。').waitFor();
  assert.equal(await proposals.locator('time').innerText(),'12 月 21 日 22:00 总结');
  assert.equal(await proposals.locator('.memory-exchange').count(),0);
  await click('下一条');
  await until(()=>sourceReads.at(-1)==='p-3');
  await click('下一条');
  await proposals.getByText('来自任务结果，没有对应的对话片段。').waitFor();
  slowSource.resolve();await sourceReturned.promise;
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
  assert.equal(await proposals.locator('.learning-note').innerText(),'建议 4');
  assert.equal(await proposals.locator('.memory-exchange').count(),0);
  await click('返回记忆');
  assert.ok(await library.locator('.saved-notes').evaluate(el=>el.scrollTop>0));
  assert.equal(await memorySearch.inputValue(),'知识记录');
  assert.deepEqual(await dimensions(),geometry);
  await memorySearch.clear();
  await assertSaved(library,107);
  await assertSaved(preferences,8);
  assert.ok(await library.locator('.saved-notes').evaluate(el=>{
    const rows=[...el.querySelectorAll('.memrow')];
    const edge=el.getBoundingClientRect().bottom;
    return rows.some(row=>Math.abs(row.getBoundingClientRect().bottom-edge)<1);
  }),'the saved list uses the space freed by the subtype tabs without clipping a row');
  await page.screenshot({path:join(work,'grouped.png'),animations:'disabled'});
  // Sample a real intermediate frame deterministically, even on a busy runner.
  const toggleGroup=async(card,open,shot)=>{
    const frame=await card.evaluate(async el=>{
      const grid=el.parentElement,root=grid.parentElement;
      const study=root.querySelector('.study-track'),search=root.querySelector('.sbar');
      const before=el.getBoundingClientRect().toJSON();
      const start=study.getBoundingClientRect().height,searchStart=search.getBoundingClientRect().top;
      const toggle=el.querySelector('.expand');
      toggle.focus();toggle.click();await Promise.resolve();
      const effects=root.getAnimations({subtree:true});
      for (const effect of effects) {effect.pause();effect.currentTime=effect.effect.getComputedTiming().endTime/2;}
      const mid=el.getBoundingClientRect().toJSON();
      return {before,mid,start,study:study.getBoundingClientRect().height,hidden:study.inert,searchStart,
        search:search.getBoundingClientRect().top,button:toggle.innerText,expanded:toggle.getAttribute('aria-expanded'),
        inert:grid.querySelectorAll('[inert]').length,focused:document.activeElement===toggle};
    });
    assert.equal(frame.inert,open?1:0);
    assert.equal(frame.hidden,open);
    assert.equal(frame.button,open?'收起':'展开');
    assert.equal(frame.expanded,String(open));
    assert.ok(frame.focused);
    if (shot) await page.screenshot({path:join(work,shot+'.png')});
    const end=await card.evaluate(async el=>{
      const grid=el.parentElement,root=grid.parentElement;
      const effects=root.getAnimations({subtree:true});
      await Promise.all(effects.map(effect=>{effect.play();return effect.finished}));
      const box=el.getBoundingClientRect(), area=grid.getBoundingClientRect();
      return {width:box.width,height:box.height,bottom:box.bottom,study:root.querySelector('.study-track').getBoundingClientRect().height,
        search:root.querySelector('.sbar').getBoundingClientRect().top,fills:['left','right','top','bottom'].every(k=>Math.abs(box[k]-area[k])<1)};
    });
    const grows=(a,b,c)=>assert.ok(open ? a<b&&b<c : a>b&&b>c,JSON.stringify({a,b,c}));
    grows(frame.before.width,frame.mid.width,end.width);
    grows(frame.before.height,frame.mid.height,end.height);
    grows(end.study,frame.study,frame.start);
    grows(end.search,frame.search,frame.searchStart);
    assert.equal(open?end.study:frame.start,0);
    assert.ok(Math.abs(frame.before.bottom-frame.mid.bottom)<1&&Math.abs(frame.before.bottom-end.bottom)<1);
    assert.equal(end.fills,open);
    assert.equal(await page.locator('.memory .group:visible').count(),open?1:2);
    assert.equal(await page.locator('.memory .study').isVisible(),!open);
    assert.ok(await memorySearch.isVisible()&&await button('配置').isVisible()&&await button('添加记忆').isVisible());
  };
  for(const card of [library,preferences]){
    await toggleGroup(card,true,card===preferences?'memory-opening':undefined);
    if (card===library) await page.screenshot({path:join(work,'expanded.png')});
    await toggleGroup(card,false,card===library?'memory-closing':undefined);
    assert.deepEqual(await dimensions(),geometry);
  }
  // Reverse while the card is still growing. Focus and layout must recover.
  await library.evaluate(async el=>{
    const toggle=el.querySelector('.expand');
    toggle.click();await Promise.resolve();
    const root=el.closest('.memory');
    for(const a of root.getAnimations({subtree:true})) a.currentTime=80;
    el.getBoundingClientRect();
    toggle.click();await Promise.resolve();
    await Promise.allSettled(root.getAnimations({subtree:true}).map(a=>a.finished));
  });
  assert.deepEqual(await dimensions(),geometry);
  assert.equal(await page.locator('.memory .group[inert]').count(),0);
  await page.emulateMedia({reducedMotion:'reduce'});
  const scrollToEnd=()=>page.locator('.memory .saved-notes').evaluateAll(lists=>lists.map(el=>{
    el.scrollTop=el.scrollHeight;
    return el.scrollTop;
  }));
  const storedOffsets=await scrollToEnd();
  assert.ok(storedOffsets[0]>0);
  await library.getByRole('button',{name:'展开',exact:true}).click();
  assert.equal(await page.locator('.memory .group:visible').count(),1);
  assert.equal(await library.evaluate(el=>el.getAnimations().length),0);
  assert.deepEqual(await page.locator('.memory .study-track').evaluate(el=>[el.offsetHeight,el.getAnimations().length]),[0,0]);
  await click('收起');assert.deepEqual(await dimensions(),geometry);
  const listOffsets=()=>page.locator('.memory .saved-notes').evaluateAll(lists=>lists.map(el=>el.scrollTop));
  assert.deepEqual(await listOffsets(),storedOffsets);
  await page.emulateMedia({reducedMotion:'no-preference'});
  await page.setViewportSize({width:960,height:700});await page.emulateMedia({colorScheme:'dark'});
  // Re-enabling motion restarts vs-arrive. Measure the card once its parent stops translating.
  const settleMemory=()=>page.locator('.vs-content > .memory').evaluate(el=>Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished)));
  await settleMemory();
  const compactOffsets=await scrollToEnd();
  assert.ok(compactOffsets.every(top=>top>0));
  await toggleGroup(preferences,true);
  await toggleGroup(preferences,false);
  await settleMemory();
  assert.deepEqual(await listOffsets(),compactOffsets,'after a size breakpoint both columns return to the last visible row');
  await preferences.locator('.expand').click();
  await page.getByRole('searchbox',{name:'搜索记忆'}).fill('知识记录 0');
  await page.locator('.memory .study').waitFor();
  assert.equal(await page.locator('.memory .group[inert]').count(),0);
  assert.equal(await library.locator('.memrow').count(),1);
  assert.equal(await library.locator('.expand').count(),0);
  assert.equal(await preferences.locator('.memrow').count(),0);
  await badge(preferences).click();await proposals.getByText('建议 102').waitFor();
  assert.equal(await proposals.locator('.summarytitle b').innerText(),'个人偏好');
  await proposals.getByRole('button',{name:'查看对话',exact:true}).waitFor();
  assert.ok(!await excerpt.isVisible());
  await click('查看对话');await dialog.getByText('今天能把测试包发给客户吗？').waitFor();
  await page.keyboard.press('Escape');await dialog.waitFor({state:'hidden'});
  assert.ok(await page.locator('.memory .group').evaluateAll(els=>els.every(el=>el.scrollWidth<=el.clientWidth+1&&el.scrollHeight<=el.clientHeight+1)));
  await page.screenshot({path:join(work,'memory-compact.png'),animations:'disabled'});
  // A new observation can update the same ID on a later page. The old click
  // must not dismiss the new text or carry over a previous global choice.
  const originalRange=await picker(proposals).innerText();
  assert.notEqual(originalRange,'全部会话');
  await chooseGlobal(proposals);
  const last=service.agent.storage.proposals(service.activeKey).find(m=>m.memoryId==='p-102');
  service.agent.storage.saveProposal({...last,text:'已更新的建议',source:{...last.source,messageIds:['om_changed']}});
  service.bump();
  await click('忽略');
  await proposals.getByText('已更新的建议').waitFor();
  assert.equal(await picker(proposals).innerText(),originalRange);
  await page.getByText('记忆建议或适用范围已更新，请重新核对。').waitFor();
  assert.equal(dismissals.length,4);
  assert.equal(service.snapshot().data.proposalCount,103);
  await page.getByRole('searchbox',{name:'搜索记忆'}).clear();
  await click('添加记忆');
  await dialog.getByRole('combobox',{name:'关联会话'}).click();
  await dialog.getByRole('option',{name:'林悦'}).click();
  await dialog.getByRole('textbox',{name:'内容'}).fill('仅在两个会话使用这条知识。');
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  await picker(dialog).click();
  await scopeDialog.getByText('全部会话',{exact:true}).waitFor();
  assert.deepEqual(await scopeDialog.locator('.scope-select b').allInnerTexts(),['仅此会话','指定会话','全部会话','仅保存']);
  await scopeDialog.getByText('指定会话',{exact:true}).click();
  await scopeDialog.getByRole('checkbox',{name:'林悦'}).uncheck();
  assert.ok(await scopeDialog.getByRole('button',{name:'确定'}).isDisabled());
  await scopeDialog.getByRole('checkbox',{name:'林悦'}).check();
  await scopeDialog.getByRole('textbox',{name:'搜索会话'}).fill('产品');
  await scopeDialog.getByRole('checkbox',{name:'产品讨论群'}).check();
  await scopeDialog.getByText('确定',{exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'2 个会话');
  await dialog.getByRole('button',{name:'保存记忆'}).click();
  await dialog.waitFor({state:'hidden'});
  const saved=service.snapshot().agent.memories.find(m=>m.text==='仅在两个会话使用这条知识。');
  assert.deepEqual(saved.allowedChatIds,['oc_fixture','oc_group']);
  await library.getByText(saved.text,{exact:true}).click();
  await dialog.getByRole('button',{name:'编辑记忆'}).click();
  const savedType=dialog.getByRole('combobox',{name:'记忆类型'});
  assert.equal(await savedType.innerText(),'知识库');
  await savedType.click();
  assert.deepEqual(await dialog.getByRole('option').allInnerTexts(),['知识库','个人偏好']);
  await dialog.getByRole('option',{name:'个人偏好',exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'2 个会话');
  await chooseGlobal(dialog);
  await savedType.click();
  await dialog.getByRole('option',{name:'知识库',exact:true}).click();
  assert.equal(await picker(dialog).innerText(),'2 个会话');
  await picker(dialog).click();
  for (const name of ['林悦','产品讨论群']) assert.ok(await scopeDialog.getByRole('checkbox',{name}).isChecked());
  await scopeDialog.getByText('取消',{exact:true}).click();
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(commands.filter(m=>m==='memory.save').length,1);
  // The saved list is larger than the snapshot. A single confirmation must
  // remove the intended row on the second page, even with concurrent reads.
  reviewVersions={memoryVersion:'saved-before-delete',proposalVersion:'unchanged'};
  service.changed();await events;
  const countBefore=service.snapshot().data.memoryCount;
  const storedMemory=id=>service.agent.storage.memories(service.activeKey).find(m=>m.memoryId===id);
  const memoryDetail=page.getByRole('dialog',{name:'记忆详情',exact:true});
  const removal=page.getByRole('dialog',{name:'删除这条记忆',exact:true});
  const openRemoval=async text=>{
    await library.getByText(text,{exact:true}).click();
    await memoryDetail.getByRole('button',{name:'删除',exact:true}).click();
    await removal.getByText(text,{exact:true}).waitFor();
  };
  assert.ok(!service.snapshot().agent.memories.some(m=>m.memoryId==='m-0'));
  await openRemoval('知识记录 0');
  await click('删除记忆');
  await button('正在删除…').waitFor();
  assert.ok(await button('正在删除…').isDisabled());
  assert.ok(await button('取消').isDisabled());
  await page.keyboard.press('Escape');
  assert.ok(await removal.isVisible());
  assert.equal(deletions.length,1);
  deleteDelay.resolve();
  await removal.waitFor({state:'hidden'});
  await page.getByText('记忆已删除。',{exact:true}).waitFor();
  assert.deepEqual(deletions.map(r=>r.params.memoryId),['m-0','m-0']);
  assert.equal(deletions[1].expectedRevision,deletions[0].expectedRevision+1);
  assert.notEqual(deletions[0].requestId,deletions[1].requestId);
  assert.equal(storedMemory('m-0'),undefined);
  assert.equal(service.snapshot().data.memoryCount,countBefore-1);
  await nav('概览');await nav('记忆');
  await library.getByText('知识记录 1',{exact:true}).waitFor({state:'attached'});
  assert.equal(await library.getByText('知识记录 0',{exact:true}).count(),0);
  assert.equal(await library.locator('header small').innerText(),'107');
  await assertSaved(library,107);
  // A real edit with unchanged ID and timestamp needs a fresh confirmation.
  await openRemoval('知识记录 1');
  const revised='更新后的知识记录';
  service.agent.storage.saveMemory({...storedMemory('m-1'),text:revised});
  reviewVersions.memoryVersion='edited';
  service.bump();
  await click('删除记忆');
  await removal.getByRole('alert').filter({hasText:'这条记忆已更新'}).waitFor();
  assert.equal(await button('删除记忆').count(),0);
  assert.equal(deletions.length,3);
  assert.equal(storedMemory('m-1').text,revised);
  await click('查看最新记忆');
  await memoryDetail.getByText(revised,{exact:true}).waitFor();
  await memoryDetail.getByRole('button',{name:'删除',exact:true}).click();
  rejectDeletion=true;
  await click('删除记忆');
  await removal.getByRole('alert').filter({hasText:'无法安全保存本机数据'}).waitFor();
  assert.equal(deletions.length,4);
  assert.equal(storedMemory('m-1').text,revised);
  assert.equal(await page.locator('.vs-error-banner').count(),0);
  await screenshot('memory-delete-error');
  rejectDeletion=false;
  await click('删除记忆');
  await removal.waitFor({state:'hidden'});
  assert.equal(deletions.length,5);
  assert.equal(storedMemory('m-1'),undefined);
  assert.equal(service.snapshot().data.memoryCount,countBefore-2);
  assert.deepEqual(storedMemory(saved.memoryId).allowedChatIds,saved.allowedChatIds);
  // Scope-only edits must not rewrite the old evidence-bearing note. The
  // generated heading stays out of the list, detail and editable text.
  await memorySearch.fill('IR 漏洞');
  const ruleRow=library.locator('.memrow').filter({hasText:ruleText});
  assert.doesNotMatch(await ruleRow.innerText(),hiddenMetadata);
  await ruleRow.getByText(ruleText,{exact:true}).click();
  await memoryDetail.getByText(ruleText,{exact:true}).waitFor();
  assert.doesNotMatch(await memoryDetail.innerText(),hiddenMetadata);
  await memoryDetail.getByRole('button',{name:'编辑记忆'}).click();
  assert.equal(await dialog.getByRole('textbox',{name:'内容'}).inputValue(),ruleText);
  assert.equal(await picker(dialog).innerText(),'仅此会话');
  assert.doesNotMatch(await dialog.innerText(),hiddenMetadata);
  await chooseGlobal(dialog);
  await screenshot('knowledge-edit');
  await dialog.getByRole('button',{name:'保存记忆'}).click();
  await dialog.waitFor({state:'hidden'});
  await ruleRow.getByText(/全部会话/).waitFor();
  assert.equal(storedMemory(legacyRule.memoryId).text,legacyRule.text);
  await ruleRow.getByText(ruleText,{exact:true}).click();
  await memoryDetail.locator('.memory-range').click();
  await memoryDetail.getByRole('button',{name:'恢复指定范围'}).waitFor();
  await memoryDetail.getByRole('button',{name:'关闭',exact:true}).click();
  await memorySearch.fill('旧版审批办法');
  const retired=library.locator('.memrow').filter({hasText:'旧版审批办法。'});
  assert.match(await retired.innerText(),/已停用/);
  assert.doesNotMatch(await retired.innerText(),hiddenMetadata);
  await retired.click();
  const retiredSwitch=memoryDetail.getByRole('switch',{name:'启用记忆'});
  assert.equal(await retiredSwitch.getAttribute('aria-checked'),'false');
  assert.ok(await retiredSwitch.isEnabled());
  assert.doesNotMatch(await memoryDetail.innerText(),hiddenMetadata);
  await memoryDetail.getByRole('button',{name:'关闭',exact:true}).click();
  assert.equal(storedMemory('experience-1').verification,'invalidated');
  assert.equal(scopeChanges.length,0);
  // A saved preference outside the first 100 is still the exact thing
  // shown to the owner. An unrelated read is safe, a changed text is not.
  const pref={...storedMemory('style-0'),text:'汇报时先给结论',category:'style',kind:'owner_preference',scope:'chat',
    trust:'owner',disabled:false,pending:false,chatId:'oc_fixture',allowedChatIds:['oc_fixture'],expiresAtMs:null};
  service.agent.storage.saveMemory(pref);
  assert.ok(!service.snapshot().agent.memories.some(m=>m.memoryId===pref.memoryId));
  reviewVersions.memoryVersion='scope-initial';
  service.changed();await events;
  await page.getByRole('searchbox',{name:'搜索记忆'}).fill('先给结论');
  await preferences.getByText(pref.text,{exact:true}).click();
  const range=memoryDetail.locator('.memory-range');
  await range.click();
  const useEverywhere=memoryDetail.getByRole('button',{name:'确认在全部会话中使用'});
  await useEverywhere.click();
  await memoryDetail.getByRole('button',{name:'恢复指定范围'}).waitFor();
  assert.equal(await range.innerText(),'全部会话');
  assert.equal(storedMemory(pref.memoryId).scope,'global');
  assert.equal(await page.locator('.vs-error-banner').count(),0);
  assert.equal(scopeChanges.length,2);
  assert.equal(scopeChanges[0].params.memoryVersion,'scope-initial');
  assert.deepEqual(scopeChanges[0].params,scopeChanges[1].params);
  assert.equal(scopeChanges[0].expectedRevision+1,scopeChanges[1].expectedRevision);
  assert.notEqual(scopeChanges[0].requestId,scopeChanges[1].requestId);
  await screenshot('memory-global');
  await memoryDetail.getByRole('button',{name:'恢复指定范围'}).click();
  await useEverywhere.waitFor();
  assert.equal(storedMemory(pref.memoryId).scope,'chat');
  const enabledMemory=memoryDetail.getByRole('switch',{name:'启用记忆'});
  await enabledMemory.click();
  await memoryDetail.getByRole('button',{name:'编辑使用范围'}).waitFor();
  assert.equal(storedMemory(pref.memoryId).disabled,true);
  await enabledMemory.click();
  await useEverywhere.waitFor();
  assert.equal(storedMemory(pref.memoryId).disabled,false);
  assert.deepEqual(scopeChanges.map(r=>r.params.action),['global','global','chat','disable','enable']);
  const revisedStyle={...storedMemory(pref.memoryId),text:'更新后的表达习惯'};
  service.agent.storage.saveMemory(revisedStyle);
  reviewVersions.memoryVersion='changed-on-another-page';
  service.bump();
  await useEverywhere.click();
  await memoryDetail.getByText(revisedStyle.text).waitFor();
  await memoryDetail.getByRole('alert').filter({hasText:'记忆或适用范围已更新'}).waitFor();
  assert.equal(scopeChanges.length,6);
  assert.equal(storedMemory(pref.memoryId).scope,'chat');
  // Overview confirms an explicit skip against the displayed turn, without
  // opening a dialog or closing a separate decision in the same chat.
  await memoryDetail.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  await nav('概览');
  await page.setViewportSize({width:1248,height:900});
  const skip={...turns[0],taskId:'skip-current',businessKey:'inbox:skip-current',status:'waiting_owner',
    source:{type:'message',messageIds:['om_notice1','om_notice2']},informationVersion:7,ownerReview:'skip',
    incoming:'<b>会议纪要</b>已发到群里，大家有空看一下就好。',reason:'模型建议无需回复，请确认是否结束此事项。',
    pendingCalls:[],pauseSource:undefined,question:undefined,updatedAtMs:clock};
  const separate={...skip,taskId:'separate',businessKey:'inbox:separate',ownerReview:'aged',
    source:{type:'message',messageIds:['om_separate']},incoming:'明天的会议时间确认了吗？',updatedAtMs:clock-1000};
  service.agent.storage.saveTask(separate);
  service.agent.storage.saveTask(skip);
  service.changed();await events;
  const suggestion=page.locator('.vo .proposal');
  const quick=suggestion.getByRole('button',{name:'确认无需回复',exact:true});
  const quickCounts=()=>[commands.filter(m=>m==='tasks.inbox').length,sends.length,modelRequests.length];
  const [writesBefore,priorSends,priorCalls]=quickCounts();
  await suggestion.getByText('青雀建议无需回复。',{exact:true}).waitFor();
  assert.match(await suggestion.locator('.cap').innerText(),/2 条消息/);
  const assertNotice=async line=>{
    assert.equal(await line.innerText(),'会议纪要已发到群里，大家有空看一下就好。');
    const highlight=line.locator('strong.message-run');
    assert.equal(await highlight.innerText(),'会议纪要');
    assert.ok(await highlight.evaluate(el=>getComputedStyle(el).display==='inline' && Number(getComputedStyle(el).fontWeight)>=700));
  };
  await assertNotice(page.locator('.vo .trigger[aria-expanded=true] .summary'));
  await page.locator('.vo .inbox').screenshot({path:join(work,'quick-no-reply.png'),animations:'disabled'});
  await suggestion.getByRole('button',{name:'查看详情'}).click();
  await assertNotice(dialog.locator('.vo-review > .vs-preserve-text'));
  await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(quickCounts(),[writesBefore,priorSends,priorCalls]);
  await page.setViewportSize({width:960,height:700});
  await page.emulateMedia({colorScheme:'light'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='light');
  assert.ok(await suggestion.evaluate(el=>[el,...el.querySelectorAll('p,button,.cap')].every(n=>n.scrollWidth<=n.clientWidth+1)));
  await page.locator('.vo .inbox').screenshot({path:join(work,'quick-no-reply-compact.png'),animations:'disabled'});
  const switchState=()=>page.locator('.vo .controls [role=switch]').evaluateAll(buttons=>buttons.map(b=>({
    checked:b.getAttribute('aria-checked'),disabled:b.disabled,opacity:getComputedStyle(b).opacity,
    thumb:getComputedStyle(b.querySelector('i'),'::after').transform,
  })));
  const beforeDismiss=await switchState();
  assert.equal(beforeDismiss.length,2);
  assert.ok(await collector.isEnabled());
  await quick.click();
  try {
    await until(()=>quickCounts()[0]===writesBefore+1);
    assert.ok(await quick.isDisabled());
    await quick.evaluate(el=>el.click());
    assert.deepEqual(await switchState(),beforeDismiss);
  } finally { dismissDelay.resolve(); }
  await page.getByText('已标记为无需回复。',{exact:true}).waitFor();
  await page.locator('.vo .inbox').getByText(separate.incoming,{exact:true}).waitFor();
  assert.equal(await dialog.count(),0);
  assert.equal(await quick.count(),0);
  assert.equal(service.agent.storage.task(skip.taskId).status,'cancelled');
  assert.equal(service.agent.storage.task(separate.taskId).status,'waiting_owner');
  assert.deepEqual(quickCounts(),[writesBefore+1,priorSends,priorCalls]);
  // An incoming update after render invalidates this decision. Do not
  // transfer a click to the new question, even though the ID is unchanged.
  service.agent.storage.saveTask({...separate,ownerReview:'skip',informationVersion:8});
  service.changed();await events;
  await quick.waitFor();
  const question='时间改到下午可以吗？';
  service.agent.storage.saveTask({...separate,question,informationVersion:9});
  service.bump();
  // A deliberate new click, away from the previous confirmation point.
  await quick.click({position:{x:18,y:16}});
  await suggestion.getByText(question,{exact:true}).waitFor();
  assert.equal(await quick.count(),0);
  assert.equal(service.agent.storage.task(separate.taskId).status,'waiting_owner');
  assert.deepEqual(quickCounts(),[writesBefore+2,priorSends,priorCalls]);

  // One conversation, two independent turns. A quick decision never writes
  // to its sibling, even when the displayed suggestion becomes a question.
  const turn={...skip,taskId:'thread-skip',businessKey:'inbox:thread-skip',updatedAtMs:clock+1,
    source:{type:'message',messageIds:['om_thread1','om_thread2']}};
  service.agent.storage.saveTask(turn);
  service.changed();await events;
  await nav('会话');
  const cardQuick=dock.getByRole('button',{name:'确认无需回复',exact:true});
  await cardQuick.waitFor();
  assert.equal(await pendingBadge.innerText(),'1');
  assert.equal(await issues.locator('.issue-number').textContent(),'1/2');
  assert.match(await dock.locator('.issue-source').innerText(),/2 条消息/);
  assert.deepEqual(await dock.locator('.skip-review button').allInnerTexts(),['查看详情','确认无需回复']);
  await dock.getByRole('button',{name:'查看详情'}).click();
  assert.match(await dock.innerText(),/2 条消息会标记为已处理/);
  assert.ok(await button('这次我回复').isVisible());
  await click('转为任务');
  assert.equal(await trackName.inputValue(),'会议纪要已发到群里，大家有空看一下就好。');
  await click('取消');
  await click('收起详情');
  await click('下一项');
  await dock.getByText(question,{exact:true}).waitFor();
  assert.equal(await cardQuick.count(),0);
  await click('上一项');
  await page.screenshot({path:join(work,'thread-no-reply.png'),animations:'disabled'});
  assert.deepEqual(quickCounts(),[writesBefore+2,priorSends,priorCalls]);
  await cardQuick.click();
  await dock.getByText(question,{exact:true}).waitFor();
  assert.equal(await issues.count(),0);
  assert.equal(await dialog.count(),0);
  assert.equal(service.agent.storage.task(turn.taskId).status,'cancelled');
  assert.equal(service.agent.storage.task(separate.taskId).status,'waiting_owner');
  assert.deepEqual(quickCounts(),[writesBefore+3,priorSends,priorCalls]);
  service.agent.storage.saveTask({...separate,ownerReview:'skip',informationVersion:10});
  service.changed();await events;
  await cardQuick.waitFor();
  assert.equal(await issues.count(),0);
  service.agent.storage.saveTask({...separate,question,informationVersion:11});
  service.bump();
  await cardQuick.press('Enter');
  await dock.getByText(question,{exact:true}).waitFor();
  assert.equal(await cardQuick.count(),0);
  assert.equal(service.agent.storage.task(separate.taskId).status,'waiting_owner');
  assert.deepEqual(quickCounts(),[writesBefore+4,priorSends,priorCalls]);
  // Native topic snapshots and filtered local pages. Do not pass these
  // approvals to the archived, non-thread-aware JS worker.
  await page.locator('.vs-error-banner button,.vs-notice-banner button').evaluateAll(buttons=>buttons.forEach(b=>b.click()));
  const grouped=structuredClone(nativeView(service.snapshot()));
  const channel={...grouped.chats.find(c=>c.chatId==='oc_group'),chatId:'oc_topics',name:'产品反馈',
    chatType:'group',chatMode:'topic',selected:true,selectable:true,decision:'allowed',paused:false,
    takenOver:true,muted:false,readMode:'inherit',actions:{read_context:true},
    activity:{kind:'message',id:'om_child_0',atMs:clock,unreadCount:1,preview:'发布时间定了吗？'}};
  grouped.chats=[channel];
  grouped.agent.enabled=true;
  grouped.agent.replySettings={scope:'both',delivery:'review'};
  grouped.agent.policies=[{chatId:channel.chatId,policyId:'topics',version:1,enabled:true,takenOver:true,
    modelConsent:true,modelFingerprint:grouped.model.fingerprint,
    autoUntil:Date.now()+60000,topicQuietUntil:{omt_1:Date.now()+60000},actions:['reply']}];
  const topicMessages=['发布安排','采购流程'].map((threadTitle,i)=>({
    threadId:'omt_'+i,threadTitle,chatId:channel.chatId,messageId:'om_child_'+i,rootId:'om_root_'+i,
    source:'peer',msgType:'text',senderName:'林悦',text:['发布时间定了吗？','申请表在哪里？'][i],createTimeMs:clock-i,
  }));
  grouped.agent.tasks=topicMessages.map((m,i)=>({
    taskId:'topic-'+i,businessKey:'inbox:topic-'+i,status:'waiting_owner',threadId:m.threadId,
    chatId:m.chatId,source:{type:'message',messageIds:[m.messageId]},incoming:m.text,updatedAtMs:m.createTimeMs,
  }));
  grouped.agent.approvals=topicMessages.map((m,i)=>({
    approvalId:'topic-draft-'+i,taskId:'topic-'+i,policyId:'topics',policyVersion:1,chatId:m.chatId,
    status:'pending',expiresAtMs:Date.now()+60000,reason:'请核对并确认这条回复。',digest:'digest-'+i,toolName:'messages_reply',
    arguments:{chatId:m.chatId,text:['周二发布。','我发你链接。'][i],parentMessageId:m.messageId,threadId:m.threadId},
  }));
  const topicReads=[];
  const priorMarks=commands.filter(m=>m==='chats.markRead').length;
  topicHistory=topicFixture(grouped,channel,topicMessages,topicReads,clock);
  await page.evaluate(s=>globalThis.pushState(s),grouped);
  const topicDraft=page.getByRole('textbox',{name:'回复草稿'});
  const topicIndex=page.locator('.topic-index');
  const assertConversation=async()=>{
    assert.ok(await search.isVisible());
    assert.equal(await chat('产品反馈').getAttribute('aria-pressed'),'true');
    assert.equal(await page.locator('.detail-title h2').innerText(),'产品反馈');
    assert.equal(await button('群话题').count(),0);
    assert.equal(await button('会话列表').count(),0);
    assert.equal(await page.getByRole('combobox',{name:'切换群聊'}).count(),0);
    assert.equal(await page.locator('.vc-list .group-topics,.vc-list .topic-mentions').count(),0);
  };
  const visibleTopic=async i=>{
    const m=topicMessages[i];
    await page.locator('.history .msg.current').filter({hasText:m.text}).waitFor();
    await assertConversation();
    assert.equal(await topicIndex.count(),0);
    assert.equal(await page.locator('.topic-bar .topic-name').innerText(),m.threadTitle);
    assert.equal(await page.locator('.history .msg').count(),1);
    assert.match(await dock.innerText(),new RegExp('回复到话题「'+m.threadTitle+'」'));
    assert.equal(topicReads.at(-1),m.threadId);
    assert.ok(await button('重新起草').isEnabled());
  };
  await visibleTopic(0);
  assert.equal(await page.locator('.detail-title .tag').innerText(),'话题群');
  assert.equal(await chat('产品反馈').locator('.unread-badge').innerText(),'1');
  await topicDraft.fill('周二下午发布。');
  await chat('产品反馈').click();
  await click('下一项');
  await visibleTopic(1);
  assert.equal(await topicDraft.inputValue(),'我发你链接。');
  assert.equal(await chat('产品反馈').locator('.unread-badge').innerText(),'1');
  assert.equal(commands.filter(m=>m==='chats.markRead').length,priorMarks,'a topic view must not acknowledge the whole group');
  assert.equal(await page.locator('.detail-title .identity small').innerText(),'此话题的新回复发送前由你确认');
  await click('审阅回复');
  await dialog.getByText('采购流程 · omt_1').waitFor();
  await dialog.getByText('在原话题内回复消息 om_child_1').waitFor();
  await click('稍后决定');
  await dialog.waitFor({state:'hidden'});
  // Viewing the entire group is a separate read action.
  channel.activity=undefined;
  await page.evaluate(s=>globalThis.pushState(s),grouped);
  await chat('产品反馈').locator('.unread-badge').waitFor({state:'detached'});
  await click('全群消息');
  await page.locator('.history .topic-link').last().waitFor();
  await assertConversation();
  assert.equal(await topicDraft.count(),0);
  assert.equal(await page.locator('.history .topic-link').count(),2);
  await click('本群话题');
  await page.locator('.topic-entry').filter({hasText:'发布安排'}).waitFor();
  await assertConversation();
  assert.equal(await topicDraft.count(),0);
  assert.equal(await page.locator('.history .topic-link').count(),2);
  assert.match(await button('本群话题').innerText(),/2/);
  await page.screenshot({path:join(work,'topic-picking.png'),animations:'disabled'});
  await page.locator('.topic-entry').filter({hasText:'发布安排'}).click();
  await visibleTopic(0);
  assert.equal(await topicDraft.inputValue(),'周二下午发布。');
  assert.doesNotMatch(await page.locator('.detail-title .identity small').innerText(),/新回复发送前|由你回复/);
  await checkTopicDirectory(page,work);
  await click('全群消息');
  await page.locator('.history .topic-link').filter({hasText:'采购流程'}).click();
  await visibleTopic(1);
  assert.equal(await topicDraft.inputValue(),'我发你链接。');
  await click('上一项');
  await visibleTopic(0);
  assert.equal(await topicDraft.inputValue(),'周二下午发布。');
  Object.assign(channel,{chatMode:'group',groupMessageType:'thread'});
  await page.evaluate(s=>globalThis.pushState(s),grouped);
  await page.locator('.detail-title .tag').filter({hasText:'群聊 · 话题模式'}).waitFor();
  assert.ok(await page.locator('.vc-thread').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  await page.screenshot({path:join(work,'topics.png'),animations:'disabled'});
  // Once both turns are handled, switching records still scopes the history.
  grouped.agent.approvals=[];
  grouped.agent.tasks.forEach(t=>Object.assign(t,{status:'completed',reason:'已回复'}));
  grouped.data.taskCount=grouped.agent.tasks.length;
  await page.evaluate(s=>globalThis.pushState(s),grouped);
  await click('已处理');
  await click('2 条处理记录');
  await dialog.locator('.vc-records button').filter({hasText:topicMessages[1].text}).click();
  await dialog.waitFor({state:'hidden'});
  await page.locator('.history .msg.current').filter({hasText:topicMessages[1].text}).waitFor();
  assert.equal(await page.locator('.history .msg').count(),1);
  assert.equal(topicReads.at(-1),topicMessages[1].threadId);
  assert.equal(await topicDraft.count(),0);
  // The directory stays on the selected conversation without a pending turn.
  await assertConversation();
  assert.equal(await page.locator('.topic-bar .topic-name').innerText(),'采购流程');
  await click('本群话题');
  await page.locator('.topic-entry').filter({hasText:'采购流程'}).waitFor();
  await page.keyboard.press('Escape');
  await topicIndex.waitFor({state:'detached'});
  await page.locator('.history .msg.current').filter({hasText:topicMessages[1].text}).waitFor();
  assert.equal(await topicDraft.count(),0);
  // Revoking access while the popover is open must discard both the
  // directory and the thread without loading the unfiltered group behind it.
  await click('本群话题');
  await topicIndex.waitFor();
  const readsBeforeRevoke=topicReads.length;
  await page.evaluate(s=>globalThis.pushState(s),{...grouped,readGrants:[]});
  await topicIndex.waitFor({state:'detached'});
  await page.getByText('当前无法读取这个话题',{exact:false}).waitFor();
  assert.equal(await page.locator('.history .msg').count(),0);
  assert.equal(await topicDraft.count(),0);
  assert.equal(topicReads.length,readsBeforeRevoke);
  await page.evaluate(s=>globalThis.pushState(s),grouped);
  await page.locator('.history .msg.current').filter({hasText:topicMessages[1].text}).waitFor();
  await checkMentionInbox(page,work,grouped);
  assert.deepEqual(quickCounts(),[writesBefore+4,priorSends,priorCalls]);
  assert.deepEqual(faults, []);
  console.log(JSON.stringify({ work, registrations, configured, pages, polls, commands, included: 3, simulatedSends: sends.length, simulatedModelCalls: modelRequests.length }));
} catch (error) {
  console.error({ work, commands, pages, faults, oauth: service.connection.oauthState });
  await page.screenshot({ path: join(work, 'failure.png') });
  throw error;
} finally {
  draftDelay.resolve();redraftDelay.resolve();deleteDelay.resolve();
  setup.resolve({ error: 'access_denied' }); login?.resolve('cancel'); identityCheck?.resolve();
  await service.shutdown(); await events; await browser.close();
}
