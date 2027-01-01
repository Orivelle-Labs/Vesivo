// Run after npm run build. The shipping Vue bundle talks to an offline IPC
// fixture. Rust tests independently verify persistence and command validation.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';
import { delegationFlow, delegationMutation } from './delegation-browser-flow.mjs';
import { delegationFeedbackFlow, feedbackMutation } from './delegation-feedback-browser-flow.mjs';
import { completedTaskFlow } from './completed-task-flow.mjs';
import { participationFlow } from './participation-browser-flow.mjs';
import { taskSwipeFlow } from './task-swipe-flow.mjs';

const out=resolve(process.env.VESIVO_TASK_SHOTS || '.local/task-browser');
mkdirSync(out,{recursive:true});
const tmp=mkdtempSync(join(out,'test-'));
const state=JSON.parse(readFileSync('crates/vesivo-core/src/oracle.json','utf8')).snapshot;
const now=Date.now();
function at(h,m=0,day=0) {
  const d=new Date(now);
  d.setDate(d.getDate()+day);
  return d.setHours(h,m,0,0);
}
Object.assign(state.connection,{sessionId:'session-a',accountAlias:'alias-a',displayName:'我的账号',identityState:'verified',
  readReady:true,scopeGranted:['im:message.send_as_user'],grantedCapabilities:['reply'],sendAvailable:false,independentStorageAccepted:true});
Object.assign(state.preferences,{automaticUpdates:false,appearance:'light'});
Object.assign(state.runtime,{paused:false,status:'running',engine:'rust'});
state.runtime.externalProfile.state='ready';
state.model={protocol:'openai-responses',ready:true,keyConfigured:true,model:'fixture',fingerprint:'a'.repeat(64)};
state.autonomousEnabled=true;
state.readGrants=[{scope:'global',automatic:true,decision:'allowed',chatIds:[],expiresAtMs:null,usage:[]}];
state.chats=['产品项目组','陈清','体验反馈群','许宁','设计评审群'].map((name,i)=>({
  chatId:'oc_'+i,chatType:i===1||i===3?'p2p':'group',name,selectable:true,selected:true,actions:{read_context:true},
  decision:'allowed',expiresAtMs:null
}));
Object.assign(state.agent,{enabled:true,status:'running',workVersion:1});
const usage={modelCalls:0,toolCalls:0,tokens:0,writes:0};
function task(id,title,chat,instruction,dueAtMs,extra={}) {
  return {taskId:id,title,chatId:'oc_'+chat,instruction,dueAtMs,localVersion:'a'.repeat(64),
    source:{type:'owner_gui',messageIds:['om_'+id]},businessKey:'local:'+id,
    completionCriteria:'本人确认完成',status:'waiting_information',localOnly:true,updatedAtMs:now,createdAtMs:at(10,25),
    usage,steps:[],...extra};
}
const agent={localOnly:false,localVersion:undefined,businessKey:'owner:agent',source:{type:'owner_gui',messageIds:[]},completionCriteria:'核对交付结果'};
const original='好，我今天下午五点前整理好项目周报，发到群里。';
const draft='大家好，明天的设计评审改到下午 3 点，会议室不变。请大家留意时间。';
let work=[
  task('report','整理并发送项目周报',0,original,at(17),{note:'补上新版的试用反馈和下周的上线计划。'}),
  task('meeting','核对会议室预订信息',1,'我今天六点前核对一下会议室的预订信息。',at(18)),
  task('feedback','汇总本周用户反馈',2,'请把本周群里的用户反馈按问题类型整理好，明天十点前给我。',at(10,0,1),{...agent,status:'running',reason:'已整理 12 条反馈，正在合并相似问题。'}),
  task('design','把设计源文件发给许宁',3,'我把设计源文件发给你。',null),
  task('notice','发送评审时间调整通知',4,'帮我告诉设计评审群，明天的评审推迟到下午三点，会议室不变。',at(16),{...agent,status:'waiting_owner',createdAtMs:at(11,8)}),
  ...[1,2,3].map(n=>task('old'+n,['发送带过去','发更新誓','发不了解誓'][n-1],0,['我给你带过去','我发誓已经更新过了','我发誓不了解这件事'][n-1],null,{legacyCandidate:true})),
  // Keep the two rows used to check reflow in the same date group even at midnight.
  ...Array.from({length:98},(_,i)=>task('done'+i,'已完成样例 '+i,3,'已核对。',null,{status:'completed',updatedAtMs:at(15)-i*60000})),
  task('tail','跨页检索回归',3,'最后一页的任务',null,{status:'completed',updatedAtMs:at(16,30,-1)})
];
state.agent.approvals=[{approvalId:'draft-id',callId:'send-notice',taskId:'notice',chatId:'oc_4',toolName:'messages_reply',arguments:{chatId:'oc_4',text:draft,sourceDocumentIds:[]},
  policyVersion:1,digest:'first',expiresAtMs:now+3600000,status:'pending',reason:'请核对并确认这条回复。'}];
state.data.bodyCount=8;
function listProjection(t) {
  if (!t.delegation && t.sourceMessages) {
    const {sourceMessages,contextMessageIds,...personal}=t;
    return personal;
  }
  if (!t.delegation) return t;
  const {sourceMessages,delegation:{events,needsRefresh,...delegation},...task}=t;
  if (delegation.feedback) {
    const {summary,...status}=delegation.feedback;
    delegation.feedback=status;
  }
  return {...task,delegation};
}
function snapshot() {
  state.agent.tasks=work.slice(0,100).map(listProjection);
  state.data.workCount=work.length;
  state.agent.overview.openCount=work.filter(t=>!t.legacyCandidate && !['completed','cancelled'].includes(t.status)).length;
  const pending=work.filter(t=>t.status==='waiting_information' && ['confirm','progress'].includes(t.participation)).length;
  if (pending) state.agent.overview.participationPending=pending;
  else delete state.agent.overview.participationPending;
  const snapshot=structuredClone(state);
  if (!work.length) delete snapshot.agent.workVersion;
  return snapshot;
}
let undo, held, changed, localHold, conflictingTask, rejectDelete=false, next=0;
function holdLocal(action) {
  const gate=Promise.withResolvers();
  localHold={action,promise:gate.promise};
  return ()=>{localHold=undefined;gate.resolve();};
}
const mutations=[], reads=[], faults=[];
async function invoke({method,requestId,params:p,expectedRevision}) {
  const revision=state.revision;
  const result=data=>({ok:true,requestId,revision:state.revision,data});
  if (method==='snapshot') return result(snapshot());
  if (method==='data.messages') return result({messages:[{chatId:p.chatId,messageId:'om-source',createTimeMs:at(10),source:'peer',
    msgType:'text',senderName:'周航',text:'周五提测暂时有风险，请和我核对。'}],total:1});
  if (method==='agent.focusList') return result({items:[{itemId:'focus-source',version:1,chatId:'oc_0',sources:['om-source'],
    title:'评审亟需跟进',summary:'评审缺席',reason:'可能延迟',suggestion:'找负责人',level:'important',status:'open',
    seen:true,ignored:false,tracking:false,at:at(10)}],more:false,days:[]});
  if (method==='tasks.work') {
    reads.push(p.offset);
    return result({tasks:work.slice(p.offset,p.offset+p.limit).map(listProjection),total:work.length,workVersion:state.agent.workVersion});
  }
  const t=work.find(t=>t.taskId===p.taskId);
  if (method==='tasks.get') {
    if (t.delegation || t.sourceMessages) return result(t);
    if (held && p.taskId==='meeting') { changed(); await held.promise; }
    const msg={messageId:'om_'+t.taskId,chatId:t.chatId,createTimeMs:at(10,25),source:'self_unattributed',text:t.instruction};
    const peer={messageId:'om_peer',chatId:t.chatId,createTimeMs:at(10,23),source:'peer',senderName:'林悦',text:'今天下班前能把本周的进展和下周计划发到群里吗？'};
    if (t.taskId==='meeting' && t.source.messageIds.includes('om_done')) {
      return result({...t,sourceMessages:[
        {...peer,senderName:'陈清',text:'会议室预订信息有变，能帮忙核对一下吗？'},msg,
        {...msg,messageId:'om_done',createTimeMs:at(10,26),text:'这个已更新了'},
      ]});
    }
    return {ok:true,requestId,revision,data:{...t,sourceMessages:t.taskId==='report'?[peer,msg]:[msg]}};
  }
  assert.equal(expectedRevision,state.revision);
  mutations.push({method,...p});
  if (method==='tasks.local' && localHold?.action===p.action) await localHold.promise;
  const receipt={};
  if (method==='tasks.deleteCompleted') {
    assert.equal(p.workVersion,state.agent.workVersion);
    const ids=new Set(p.taskIds);
    assert.ok(ids.size && ids.size===p.taskIds.length);
    const targets=work.filter(t=>ids.has(t.taskId));
    assert.equal(targets.length,ids.size);
    assert.ok(targets.every(t=>t.status==='completed' && !t.bodyDeleted));
    if (rejectDelete) {
      const reason=rejectDelete;
      rejectDelete=false;
      if (reason!=='domain') {
        if (reason==='expired' || reason==='edited') state.data.bodyCount--;
        if (reason==='inbox') state.data.bodyCount++;
        if (reason==='relogin') state.connection.sessionId='session-c';
        if (reason==='changed') state.agent.workVersion++;
        if (reason==='changed' || reason==='edited') targets[0].title+='（已更新）';
        return {ok:false,requestId,revision:++state.revision,error:{kind:'conflict',code:'stale_revision',message:'状态已变化，请刷新后再确认。'}};
      }
      return {ok:false,requestId,revision,error:{kind:'conflict',message:'已完成任务已变化，请重新核对后再删除。'}};
    }
    work.splice(0,work.length,...work.filter(t=>!ids.has(t.taskId)));
    undo=undefined;
    receipt.deletedTaskIds=p.taskIds;
  } else if (method==='tasks.local') {
    if (p.action==='undo') {
      assert.equal(p.changeId,undo.id);work=undo.rows;undo=undefined;
    } else {
      receipt.changeId='undo-'+ ++next;
      undo={id:receipt.changeId,rows:structuredClone(work)};
      if (p.action==='review') {
        for (const choice of p.entries) {
          const old=work.find(t=>t.taskId===choice.taskId);
          assert.equal(choice.version,old.localVersion);
          old.legacyCandidate=false;
          if (choice.choice==='remove') old.status='cancelled';
          else {old.title=choice.title || old.instruction;receipt.taskId ||= old.taskId;}
        }
      } else if (p.action==='create') {
        receipt.taskId='new-'+next;
        work.push(task(receipt.taskId,p.title,0,'',p.dueAtMs,{note:p.note,dueDay:p.dueDay,chatId:'',source:{type:'owner_gui',messageIds:[]},businessKey:'personal:new'}));
      } else {
        assert.equal(p.version,t.localVersion);receipt.taskId=t.taskId;
        if (p.action==='edit') {
          Object.assign(t,{title:p.title,note:p.note,dueDay:p.dueDay,dueAtMs:p.dueAtMs});
          delete t.participation;
        } else if (p.action==='accept') {
          assert.ok(t.localOnly && t.status==='waiting_information' && ['confirm','progress'].includes(t.participation));
          t.participation='action';
        } else if (p.action==='dismissProgress') {
          assert.ok(t.localOnly && t.status==='waiting_information' && t.participation==='progress');
          t.participation=t.beforeProgress;
          delete t.beforeProgress;
          delete t.lastProgress;
          t.contextMessageIds.pop();
          t.sourceMessages.pop();
          t.localVersion='c'.repeat(64);
          t.updatedAtMs=at(13,1);
        } else t.status=({complete:'completed',remove:'cancelled',reopen:'waiting_information',pause:'paused',resume:'waiting_information'})[p.action];
        if (p.action==='reopen') t.result=null;
      }
    }
  } else if (method==='tasks.delegate') {
    if (p.action==='confirm' && p.taskId===conflictingTask) {
      conflictingTask=undefined;
      return {ok:false,requestId,revision,error:{kind:'conflict',message:'相关会话有变化，请重新核对后再发送。'}};
    }
    const args={state,work,task,agent,request:p,receipt};
    if (!feedbackMutation(args)) delegationMutation(args);
  } else if (method==='tasks.create') {
    receipt.taskId='resources-'+ ++next;
    work.push(task(receipt.taskId,p.title,0,p.instruction,p.dueAtMs,{...agent,...p,status:'queued'}));
  } else if (method==='tasks.update') {
    assert.equal(t.localOnly,false);
    Object.assign(t,p);
  } else if (method==='tasks.control') {
    t.status=p.action==='pause'?'paused':'running';
  } else if (method==='tasks.inbox') {
    assert.equal(p.action,'answer');
    assert.equal(p.version,t.informationVersion);
    assert.ok(t.question && p.note.trim());
    Object.assign(t,{status:'queued',question:undefined,questionKind:undefined,suggestions:undefined});
  } else if (method==='approvals.decide') {
    state.agent.approvals=[];
    work.find(t=>t.taskId==='notice').status=p.decision==='approve'?'queued':'paused';
  } else throw Error('Unexpected '+method);
  state.revision++; state.agent.workVersion++;
  return result({...snapshot(),taskChange:receipt});
}

const browser = await chromium.launchPersistentContext(join(tmp,'profile'), {
  executablePath:process.env.VESIVO_UI_CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless:true,locale:'zh-CN',viewport:{width:1248,height:868},deviceScaleFactor:1,
  env:{...process.env,HOME:tmp,TMPDIR:tmp,XDG_CACHE_HOME:tmp,XDG_CONFIG_HOME:tmp},
  args:['--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-breakpad','--no-first-run']
});
const page=browser.pages()[0];
page.setDefaultTimeout(4500);
page.on('pageerror',e=>faults.push(e.message));
page.on('console',m=>{ if (m.type()==='error') faults.push(m.text().slice(0,200)); });
try {
  await browser.route('**/*',route=>{
    const url=new URL(route.request().url());
    if (url.origin!=='https://vesivo.test' || !/^\/(assets\/[\w.-]+\.(js|css|svg|webp))?$/.test(url.pathname)) return route.abort();
    return route.fulfill({path:join(resolve(process.env.VESIVO_TASK_DIST || 'dist'),url.pathname==='/'?'index.html':url.pathname)});
  });
  await page.exposeFunction('callService',async r=>{try{return await invoke(r);}catch(e){faults.push(e.message);throw e;}});
  await page.addInitScript(()=>{
    const handlers=[],listeners={};
    globalThis.isTauri=true;
    globalThis.pushState=payload=>listeners['vesivo://state']?.({payload});
    globalThis.__TAURI_INTERNALS__={
      transformCallback:fn=>handlers.push(fn)-1,
      invoke:async(cmd,args)=>{
        if(cmd==='plugin:event|listen'){listeners[args.event]=handlers[args.handler];return args.handler;}
        if(cmd==='plugin:event|unlisten'||cmd==='menubar_publish')return;
        if(cmd==='vesivo_call'){
          const reply=await globalThis.callService(args.request);
          // Exercise the native event-before-reply order for a single deletion;
          // the batch flow receives the snapshot only through the reply.
          if(reply.ok && reply.data?.taskChange?.deletedTaskIds?.length===1) globalThis.pushState(structuredClone(reply.data));
          return reply;
        }
        throw Error('Unexpected '+cmd);
      }
    };
  });
  const push=async()=>{state.revision++;await page.evaluate(s=>globalThis.pushState(s),snapshot());};
  const el=s=>page.locator(s);
  const dialog=page.getByRole('dialog');
  const button=(name,parent=page)=>parent.getByRole('button',{name,exact:true});
  const click=(name,parent)=>button(name,parent).click();
  const hero=el('.vt .hero h2');
  const tab=k=>el('[data-tab="'+k+'"]').click();
  const shot=async name=>{
    await page.evaluate(()=>document.fonts.ready);
    await page.screenshot({path:join(out,name+'.png'),animations:'disabled'});
    const overflow=await page.evaluate(()=>[...document.querySelectorAll('.vt-content,.vt,.board,.left,.right,.details,.feed,.vs-reka-dialog,.vt-review,.vt-form')].filter(el=>el.clientWidth && el.scrollWidth>el.clientWidth+1).map(el=>[el.className,el.clientWidth,el.scrollWidth]));
    assert.deepEqual(overflow,[],name+JSON.stringify(overflow));
  };
  await page.goto('https://vesivo.test/#/tasks');
  await page.getByText('林悦',{exact:true}).waitFor();
  assert.equal(await el('.vs-toolbar,.vs-breadcrumb').count(),0);
  assert.equal(await el('.vt .head[data-tauri-drag-region] h1').innerText(),'任务');
  const mark=el('.vs-brand-mark');
  await mark.evaluate(host=>{
    window.nods=0;
    new MutationObserver(()=>{ if(host.dataset.motion==='nod') window.nods++; })
      .observe(host,{attributes:true,attributeFilter:['data-motion']});
  });
  const nods=()=>page.evaluate(()=>window.nods);
  await shot('tasks');
  assert.equal(await el('.vt .task').count(),4);
  assert.deepEqual(reads,[0,100]);
  assert.equal(await el('.vs-nav-item.is-active .vs-nav-count').innerText(),'5');
  await click('核对旧任务 3 条');
  await dialog.waitFor();
  await shot('review');
  await click('稍后处理',dialog);
  const switchTabs=keys=>el('.vt .board').evaluate(async (board,keys)=>{
    const bar=board.querySelector('.tabbar');
    for (const key of keys) {
      bar.querySelector('[data-tab="'+key+'"]').click();
      await new Promise(requestAnimationFrame);
    }
    const effects=bar.getAnimations({subtree:true});
    const slide=effects.some(a=>a.transitionProperty==='transform');
    const fades=[...board.querySelectorAll('.feed,.right')].filter(pane=>
      pane.getAnimations().some(a=>a.animationName==='vs-reveal')).map(pane=>pane.className);
    await Promise.allSettled(effects.map(a=>a.finished));
    const active=bar.querySelector('[aria-pressed=true]');
    const line=getComputedStyle(bar,'::before');
    const aligned=new DOMMatrix(line.transform).m41===active.offsetLeft && parseFloat(line.width)===active.offsetWidth;
    const staticLine=getComputedStyle(active,'::after').display!=='none';
    return {tab:active.dataset.tab,slide,fades,aligned,staticLine};
  },keys);
  await page.emulateMedia({reducedMotion:'no-preference'});
  assert.deepEqual(await switchTabs(['done','todo','confirm']),
    {tab:'confirm',slide:true,fades:['feed','right'],aligned:true,staticLine:false});
  await el('.agent-draft').waitFor();
  await shot('approval');
  const search=page.getByRole('searchbox');
  const heading=async title=>hero.getByText(title,{exact:true}).waitFor();
  const undoLast=async()=>{await click('撤销');await el('.snack').getByText('已撤销',{exact:true}).waitFor();};
  await page.emulateMedia({reducedMotion:'reduce'});
  assert.deepEqual(await switchTabs(['todo']),{tab:'todo',slide:false,fades:[],aligned:false,staticLine:true});
  await page.emulateMedia({reducedMotion:'no-preference'});
  for(const [width,height] of [[1440,900],[1024,740],[862,678],[390,844]]) {
    await page.setViewportSize({width,height});
    await shot('width-'+width);
  }
  await click('查看 整理并发送项目周报');
  await shot('narrow-detail');
  await click('任务列表');
  await click('核对旧任务 3 条');
  await shot('narrow-review');
  await click('稍后处理',dialog);
  await page.setViewportSize({width:1248,height:868});
  state.preferences.appearance='dark';await push();
  await el('html[data-vs-theme="dark"]').waitFor();
  await shot('dark');
  state.preferences.appearance='light';await push();
  assert.equal(reads.length,2);
  await click('产品项目组');
  await dialog.getByText('林悦',{exact:true}).waitFor();
  await click('关闭',dialog);
  await search.fill('跨页检索');
  assert.equal(await hero.count(),0);
  await tab('done');
  await heading('跨页检索回归');
  await search.fill('没有这项工作');await click('清除搜索');
  await tab('todo');await search.fill('许宁');
  await heading('把设计源文件发给许宁');
  await search.fill('');await tab('todo');
  held=Promise.withResolvers();
  const started=new Promise(resolve=>{changed=resolve;});
  await click('查看 核对会议室预订信息');await started;
  await click('查看 整理并发送项目周报');
  await page.getByText('林悦',{exact:true}).waitFor();
  held.resolve();
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
  await heading('整理并发送项目周报');
  assert.ok(!(await el('.right').innerText()).includes('核对一下会议室'));
  assert.equal(mutations.length,0);
  // An automatic completion arrives while the personal task is selected.
  const meeting = work.find(t=>t.taskId==='meeting');
  await click('查看 '+meeting.title);
  await heading(meeting.title);
  const beforeCount = state.agent.overview.openCount;
  const beforeWrites = mutations.length;
  Object.assign(meeting,{status:'completed',source:{type:'owner_gui',messageIds:['om_meeting','om_done']},
    lastProgress:'这个已更新了',result:{summary:'根据你在飞书的回复标记完成。',evidence:{source:'owner_message',messageIds:['om_done'],atMs:at(10,26)}},
    localVersion:'c'.repeat(64),updatedAtMs:Date.now()});
  state.agent.workVersion++;
  await push();
  await button('查看 '+meeting.title).waitFor({state:'detached'});
  assert.equal(await el('.vs-nav-item.is-active .vs-nav-count').innerText(),String(beforeCount-1));
  await tab('done');
  await click('查看 '+meeting.title);
  await el('.right .msg').filter({hasText:'完成依据'}).getByText('这个已更新了',{exact:true}).waitFor();
  await el('.right .msg').filter({hasText:'我的原话'}).getByText(meeting.instruction,{exact:true}).waitFor();
  await el('.right .props').getByText('今天 10:26 完成',{exact:true}).waitFor();
  assert.equal(mutations.length,beforeWrites);
  await search.fill('会议室');
  await shot('completed-from-reply');
  await search.fill('');
  await click('重新打开',el('.foot'));
  await heading(meeting.title);
  assert.equal(await el('[data-tab="todo"]').getAttribute('aria-pressed'),'true');
  assert.equal(mutations.at(-1).action,'reopen');
  assert.equal(mutations.at(-1).taskId,meeting.taskId);
  await el('.right').getByText('这个已更新了',{exact:true}).waitFor();
  assert.equal(await el('.right').getByText('完成依据',{exact:true}).count(),0);
  await click('查看 整理并发送项目周报');
  await heading('整理并发送项目周报');
  await click('核对旧任务 3 条');
  assert.equal(await dialog.locator('.vt-options button[aria-pressed="true"]').count(),3);
  const entries=dialog.locator('.vt-entry');
  await click('改标题',entries.first());
  const rename=dialog.getByLabel('新标题 1');
  await rename.fill('');
  assert.ok(await button('应用选择',dialog).isDisabled());
  await rename.fill('带上打印好的合同');
  await click('移出',entries.nth(1));await click('移出',entries.nth(2));
  state.data.bodyCount++;await push();
  assert.equal(await rename.inputValue(),'带上打印好的合同');
  await shot('review-edit');
  await click('应用选择',dialog);
  await heading('带上打印好的合同');
  assert.equal(await el('.review-open').count(),0);
  assert.deepEqual(mutations.at(-1).entries.map(e=>e.choice),['edit','remove','remove']);
  await undoLast();
  await el('.review-open').waitFor();
  const finishCompletion=holdLocal('complete');
  const finishReport=button('标记完成 整理并发送项目周报');
  await finishReport.click();
  try {
    assert.ok(await finishReport.isDisabled());
    assert.ok(await button('标记完成 核对会议室预订信息').isEnabled());
    await click('新建待办',el('.head'));
    await dialog.getByLabel('任务标题').fill('尚未提交的新任务');
  } finally { finishCompletion(); }
  await el('.snack').getByText(/已标记完成/).waitFor();
  assert.equal(await dialog.getByLabel('任务标题').inputValue(),'尚未提交的新任务');
  assert.equal(await nods(),0,'automatic completion and a late receipt while typing stay quiet');
  await click('取消',dialog);
  assert.equal(await el('.vt .task').count(),3);
  await undoLast();
  await heading('整理并发送项目周报');
  await click('编辑',el('.foot'));
  await dialog.getByLabel('任务标题').fill('整理周报修订稿');
  await dialog.getByLabel('备注').fill('核实统计数据');
  await click('未设日期',dialog);await click('保存',dialog);
  await heading('整理周报修订稿');
  await el('.props').getByText('未设截止时间').waitFor();
  assert.equal(await el('.msg.mine p').innerText(),original);
  await undoLast();
  await click('这不是任务');
  await click('移出待办',dialog);
  await el('.snack').getByText(/已移出待办/).waitFor();
  await undoLast();
  await click('新建待办',el('.head'));
  await shot('new');
  assert.equal(await dialog.getByLabel('具体要求').count(),0);
  assert.equal(await button('交给青雀',dialog).count(),0);
  await dialog.getByLabel('任务标题').fill('周五整理测试结果');
  await dialog.getByLabel('备注').fill('补充各端的验证数据');
  await click('明天',dialog);
  await dialog.locator('input[type=time]').fill('16:15');
  await click('新建待办',dialog);
  await heading('周五整理测试结果');
  assert.equal(mutations.at(-1).action,'create');
  assert.equal(mutations.at(-1).dueAtMs,at(16,15,1));
  assert.ok(!('chatId' in mutations.at(-1)));
  await click('编辑',el('.foot'));
  await click('暂停跟进',dialog);
  await click('恢复跟进',el('.foot'));
  await el('.snack').getByText(/已恢复跟进/).waitFor();
  assert.deepEqual(mutations.slice(-2).map(m=>[m.method,m.action]),[['tasks.local','pause'],['tasks.local','resume']]);
  await click('标记完成',el('.foot'));
  await el('.snack').getByText(/已标记完成/).waitFor();
  assert.equal(await nods(),1,'manual completion gives one nod');
  await tab('done');await click('查看 周五整理测试结果');await click('重新打开');
  await heading('周五整理测试结果');
  assert.equal(await el('[data-tab="todo"]').getAttribute('aria-pressed'),'true');
  await click('查看 汇总本周用户反馈');
  await click('暂停跟进');await click('恢复跟进');
  await button('暂停跟进').waitFor();
  assert.deepEqual(mutations.slice(-2).map(m=>m.action),['pause','resume']);
  // Existing single-chat delegations remain editable after creation moves
  // to a distinct plan/confirm workflow.
  work.push(task('legacy-delegation','核对排期表',0,'和群里上周的排期比对一下',null,
    {...agent,status:'waiting_information',completionCriteria:'列出变化'}));
  state.agent.workVersion++;await push();
  await click('查看 核对排期表');
  await heading('核对排期表');
  await button('暂停跟进',el('.foot')).waitFor();
  await button('继续跟进').waitFor();
  await click('编辑任务');
  assert.equal(await dialog.getByLabel('具体要求').count(),0);
  await dialog.getByLabel('任务标题').fill('复核项目排期表');
  await dialog.getByLabel('完成条件').fill('列出各阶段交付日期的变化');
  await click('保存',dialog);
  await heading('复核项目排期表');
  assert.deepEqual(mutations.at(-1),{method:'tasks.update',title:'复核项目排期表',completionCriteria:'列出各阶段交付日期的变化',
    dueAtMs:null,taskId:work.at(-1).taskId});
  await tab('confirm');
  state.connection.grantedCapabilities=[];await push();
  await page.getByText('请先在飞书连接中补充发送权限。',{exact:true}).waitFor();
  assert.ok(await button('确认发送',el('.foot')).isDisabled());
  assert.ok(await button('编辑草稿').isEnabled());
  assert.ok(await button('不发送',el('.foot')).isEnabled());
  state.connection.grantedCapabilities=['reply'];await push();
  await click('确认发送',el('.foot'));
  await dialog.getByText('我已核对收件人、正文和引用。').click();
  state.connection.grantedCapabilities=[];await push();
  await dialog.getByText('请先在飞书连接中补充发送权限。',{exact:true}).waitFor();
  assert.ok(await button('确认发送',dialog).isDisabled());
  state.connection.grantedCapabilities=['reply'];
  state.agent.approvals[0].digest='replacement';
  state.agent.approvals[0].arguments.text='更新的草稿需要重新核对。';
  await push();
  await dialog.waitFor({state:'hidden'});
  await el('.agent-draft p').getByText('更新的草稿需要重新核对。').waitFor();
  assert.ok(!mutations.some(m=>m.method==='approvals.decide'));
  await click('编辑草稿');
  const changedDraft='评审调整到下午三点，请大家留意。';
  await dialog.getByLabel('消息正文').fill(changedDraft);
  await click('保存草稿',dialog);
  await el('.agent-draft p').getByText(changedDraft).waitFor();
  await tab('todo');await tab('confirm');
  await el('.agent-draft p').getByText(changedDraft).waitFor();
  await click('不发送',el('.foot'));
  await click('返回',dialog);
  await click('确认发送',el('.foot'));
  assert.ok(await button('确认发送',dialog).isDisabled());
  assert.equal(await dialog.getByLabel('最终发送正文').inputValue(),changedDraft);
  assert.ok(!mutations.some(m=>m.method==='approvals.decide'));
  await dialog.getByText('我已核对收件人、正文和引用。').click();
  await click('确认发送',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(mutations.at(-1),{method:'approvals.decide',approvalId:'draft-id',decision:'approve',replyText:changedDraft,review:true});
  assert.equal(await nods(),1,'approval alone only queues the message');
  const notice=work.find(t=>t.taskId==='notice');
  notice.steps=[{stepId:'send-notice',name:'messages_reply',status:'completed',result:{status:'verified'}}];
  notice.status='completed';
  state.agent.workVersion++;
  await push();
  await el('.vs-brand-mark[data-motion="nod"]').waitFor({state:'detached'});
  await push();
  assert.equal(await nods(),2,'the verified write gives one nod across repeated state events');
  const delegated=work.at(-1);
  Object.assign(delegated,{status:'waiting_owner',question:'这次要调整交付范围吗？',informationVersion:7,suggestions:['保持原范围','先了解新增需求']});
  state.agent.workVersion++;
  await push();
  await tab('confirm');
  const decision=page.getByLabel('你的决定');
  await decision.waitFor();
  assert.equal(await decision.inputValue(),'');
  assert.equal(await button('重新核验').count(),0);
  assert.ok(await button('提交并继续跟进').isDisabled());
  await click('保持原范围');
  assert.equal(await decision.inputValue(),'保持原范围');
  assert.ok(await button('提交并继续跟进',el('.foot')).isEnabled());
  await shot('task-decision');
  delegated.informationVersion++;
  state.agent.workVersion++;
  await push();
  await page.waitForFunction(()=>document.querySelector('.task-answer textarea')?.value==='');
  await decision.fill('   ');
  assert.ok(await button('提交并继续跟进').isDisabled());
  await decision.fill('  等我看完需求再定  ');
  await click('提交并继续跟进');
  await decision.waitFor({state:'hidden'});
  assert.deepEqual(mutations.at(-1),{method:'tasks.inbox',action:'answer',taskId:delegated.taskId,version:8,note:'等我看完需求再定'});
  Object.assign(delegated,{status:'waiting_owner',questionKind:'fact',question:'你见到小林了吗？',
    informationVersion:9,suggestions:['见到了','没见到']});
  state.agent.workVersion++;
  await push();
  await tab('confirm');
  const factInput=page.getByRole('textbox',{name:'实际情况'});
  await factInput.waitFor();
  assert.equal(await factInput.inputValue(),'');
  assert.equal(await page.getByRole('group',{name:'实际情况'}).locator('[aria-pressed=true]').count(),0);
  assert.ok(await button('提交并继续跟进').isDisabled());
  await click('没见到');
  assert.equal(await factInput.inputValue(),'没见到');
  await click('提交并继续跟进');
  await factInput.waitFor({state:'hidden'});
  assert.deepEqual(mutations.at(-1),{method:'tasks.inbox',action:'answer',taskId:delegated.taskId,version:9,note:'没见到'});
  await delegationFlow({page,state,work,mutations,push,at,el,button,click,tab,shot,dialog,
    rejectNextConfirmation:id=>{conflictingTask=id;}});
  await completedTaskFlow({page,state,work,mutations,push,el,button,click,tab,shot,dialog,search,
    rejectNextDelete:(reason='domain')=>{rejectDelete=reason;}});
  await delegationFeedbackFlow({page,state,task,agent,work,mutations,push,at,el,button,click,tab,shot,dialog});
  await tab('todo');
  await click('查看 整理并发送项目周报');
  await click('编辑',el('.foot'));
  const originalTask=work.find(t=>t.taskId==='report');
  originalTask.localVersion='b'.repeat(64);state.agent.workVersion++;
  await push();
  await dialog.getByText('任务已变化，请关闭后重新编辑。').waitFor();
  assert.ok(await button('保存',dialog).isDisabled());
  state.connection.sessionId='session-b';
  work=[];state.agent.workVersion++;state.data.bodyCount=0;
  await push();await dialog.waitFor({state:'hidden'});
  await page.getByText('暂无任务',{exact:true}).waitFor();
  assert.equal(await el('[data-tab="todo"]').getAttribute('aria-pressed'),'true');
  assert.ok(!(await page.locator('body').innerText()).includes(original));
  assert.equal(await el('.snack').count(),0);
  work.push(task('last','最后一项已完成',2,'',null,{status:'completed'}));
  state.agent.workVersion++;await push();
  await tab('done');
  await click('查看 最后一项已完成');
  await click('删除任务');
  const beforeLogin=mutations.length;
  rejectDelete='relogin';
  await click('确认删除',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.equal(await el('[data-tab="todo"]').getAttribute('aria-pressed'),'true','a new session resets the workspace');
  assert.equal(await el('.vs-error-banner').count(),0,'stale confirmation feedback must not leak into the new session');
  assert.equal(mutations.length,beforeLogin+1);
  assert.equal(work.length,1);
  await tab('done');
  await click('查看 最后一项已完成');
  await click('删除任务');
  const lastDelete=mutations.length;
  rejectDelete='inbox';
  await click('确认删除',dialog);
  await dialog.waitFor({state:'hidden'});
  await page.getByText('暂无任务',{exact:true}).waitFor();
  assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true');
  assert.equal(work.length,0);
  assert.equal(mutations.length,lastDelete+2);
  assert.deepEqual(mutations.at(-1),mutations.at(-2));
  assert.deepEqual(mutations.at(-1).taskIds,['last']);
  await participationFlow({page,state,task,getWork:()=>work,at,mutations,push,el,button,click,tab,shot,heading,dialog,undoLast,search});
  await taskSwipeFlow({page,state,task,work,at,mutations,push,el,click,tab,heading,dialog,undoLast,search,holdLocal});
  assert.deepEqual(faults,[]);
  console.log('Task workspace passed',JSON.stringify({mutations:mutations.length,reads:reads.length}));
} catch(e) {
  console.error(faults, (await page.locator('body').innerText()).slice(0,650));
  await page.screenshot({path:join(out,'failed.png'),animations:'disabled'});
  throw e;
} finally {await browser.close();}
