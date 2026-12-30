// Imported by tasks-browser-flow.mjs. All requests terminate in this fixture,
// including confirmation and reconciliation. There is no Feishu transport.
import assert from 'node:assert/strict';

const draft='陈总，我明天下午有点私事，想请半天假，您看可以吗？';
const person='oc_1', original='oc_0', extra='oc_2';
const candidates=[{chatId:person,reason:'上次审批请假的主管'},{chatId:'oc_3',reason:'同名同事'},
  {chatId:original,threadId:'omt-review',messageId:'om-review',reason:'评审议题'},
  {chatId:original,threadId:'omt-release',messageId:'om-release',reason:'发布议题'}];
function advance(task,stage,patch={}) {
  task.informationVersion++;
  task.delegation={...task.delegation,stage,...patch};
  task.status=({planning:'queued',waiting:'waiting_information',sending:'running',unknown:'unknown',
    paused:'paused',completed:'completed'})[stage] || 'waiting_owner';
}
export function delegationMutation({state,work,task,agent,request:r,receipt}) {
  if (r.action==='dismiss') {
    state.agent.delegationSuggestions=state.agent.delegationSuggestions.filter(s=>s.suggestionId!==r.suggestionId);
    return;
  }
  let t=work.find(t=>t.taskId===r.taskId);
  if (t) assert.equal(r.version,t.informationVersion);
  if (r.action==='plan') {
    assert.ok(r.instruction.trim());
    if (!t) {
      t=task('plan-'+work.length,'明天下午请假',1,r.instruction,null,
        {...agent,informationVersion:0,businessKey:'delegate:synthetic',completionCriteria:'获得主管明确答复'});
      work.push(t);
    }
    t.chatId=r.chatId || person;
    t.instruction=r.instruction;
    advance(t,r.suggestionId?'clarify':r.messageId==='om-release'?'first':r.taskId && r.chatId===original && !r.messageId?'observe':'planning',
      {kind:'ask',plan:'等待主管明确答复。今天 15:00 核对最新进展。',candidates,confirmed:false,...(r.messageId==='om-release'?{draft:'周五发布安排确定了吗？'}:{})});
  } else if (r.action==='confirm') {
    assert.ok(!t.delegation.needsRefresh);
    if (t.delegation.stage==='observe') assert.ok(!('text' in r));
    else assert.ok(r.text?.trim());
    advance(t,'waiting',{draft:undefined,confirmed:true});
  } else if (r.action==='refresh') {
    assert.ok(t.delegation.confirmed && ['first','expand','follow'].includes(t.delegation.stage));
    t.chatId=t.delegation.originChatId;
    advance(t,'waiting',{needsRefresh:false,draft:undefined});
  } else if (r.action==='decline' && t.delegation.stage==='expand') {
    t.chatId=t.delegation.originChatId;
    advance(t,'waiting',{draft:undefined});
  } else if (r.action==='decline' || r.action==='pause') advance(t,'paused');
  else if (r.action==='resume') advance(t,'first',{draft});
  else if (r.action==='answer') {
    delete t.question;
    if (r.chatId) {
      assert.ok(t.delegation.canSelectContact);
      t.chatId=r.chatId;
      advance(t,'expand',{candidates:[{chatId:r.chatId,reason:'你指定的协助对象'}],draft:'请问今天能协助核对环境吗？',canSelectContact:false});
    } else advance(t,'follow',{draft:'暂时按原排期推进，可以再核对一下吗？'});
  }
  else if (r.action==='complete' || r.action==='recheck') advance(t,'completed');
  else if (r.action==='cancel') t.status='cancelled';
  else if (r.action==='archive') {
    t.result={evidence:{confirmedBy:'owner_archive'}};
    advance(t,'completed',{summary:'本人已自行核实并归档，平台发送结果仍未知。'});
  }
  else if (r.action==='personal') {
    advance(t,'completed',{summary:'已转为个人待办，仍需本人办理。'});
    t=task('owner-'+work.length,'提交正式申请',1,'提交飞书申请',null);
    work.push(t);
  } else throw Error('unexpected delegation action '+r.action);
  receipt.taskId=t.taskId;
}

export async function delegationFlow({page,state,work,mutations,push,at,el,button,click,tab,shot,dialog,rejectNextConfirmation}) {
  const panel=el('.delegation');
  const label=text=>panel.getByText(text,{exact:true});
  const text=panel.getByRole('textbox');
  const last=()=>mutations.at(-1);
  const next=async()=>{state.agent.workVersion++;await push();};
  const auto=()=>{state.agent.replySettings={scope:'both',delivery:'auto'};};
  Object.assign(state.readGrants[0],{grantId:'grant',chatIds:state.chats.map(c=>c.chatId)});
  state.agent.policies=state.chats.map(c=>({chatId:c.chatId,enabled:true,version:1,modelConsent:true,readGrantId:'grant',
    actions:['reply','follow_up'],modelFingerprint:state.model.fingerprint}));
  state.chats[1].marker=true;
  state.chats[3].name=state.chats[1].name;
  auto();await push();
  const initial=mutations.length;
  if (await button('关闭提示').isVisible()) await click('关闭提示');
  if (await el('.vs-notice-banner').isVisible()) await click('关闭',el('.vs-notice-banner'));
  await tab('todo');
  await click('交给青雀',el('.head'));
  assert.ok(await button('生成计划').isDisabled());
  assert.equal(await button('查资料或安排日程').count(),0,'reply-only policies have no resource task entry');
  await click('帮我跟王总请个假，明天下午有点私事。');
  assert.match(await text.inputValue(),/王总/);
  const instruction='帮我跟陈总请个假，明天下午有点私事。';
  await text.fill(instruction);
  await shot('delegation-compose');
  await click('生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction});
  const t=work.at(-1);
  const stage=async (name,patch)=>{advance(t,name,patch);await next();};
  await stage('clarify');
  await label('待选对象').waitFor();
  assert.equal(await el('.delegate-candidates button[aria-pressed=true]').count(),0);
  assert.ok(await button('重新生成计划').isDisabled());
  await el('.delegate-candidates button').filter({hasText:'上次审批请假的主管'}).click();
  await click('重新生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',taskId:t.taskId,version:2,instruction,chatId:person});
  await stage('first',{draft});
  await label('首次确认').waitFor();
  assert.equal(await el('[data-tab="confirm"]').getAttribute('aria-pressed'),'true');
  assert.equal(await panel.getByRole('combobox').count(),0);
  assert.equal(await button('重新核对',panel).count(),0,'the initial owner plan can still be edited');
  assert.equal(await text.inputValue(),draft);
  assert.doesNotMatch(await panel.innerText(),/（由 Vesivo 代回复）/);
  assert.match(await panel.innerText(),/按全局设置自动发送/);
  assert.match(await panel.innerText(),/每轮.*2 次.*4 小时/);
  assert.equal(mutations.length,initial+2,'automatic global delivery does not release the first draft');
  assert.match(await panel.innerText(),/私聊 · oc_1/,'distinguish namesakes in the actual confirmation');
  state.agent.overview.upcoming=[{taskId:t.taskId,chatId:t.chatId,title:t.title,dueAtMs:null,status:t.status,updatedAtMs:t.updatedAtMs,delegated:true}];
  await push();
  await el('.vs-nav-item[href="#/overview"]').click();
  await el('.vo .jobinfo.delegated').waitFor();
  assert.equal(await el('.vo .job .todo').count(),0);
  await el('.vo .jobinfo.delegated').click();
  await label('首次确认').waitFor();
  assert.ok(page.url().endsWith('#/tasks?task='+t.taskId));
  assert.equal(mutations.length,initial+2);
  state.agent.overview.upcoming=[];
  const banner=el('.vs-notice-banner');
  for (const [kind,label] of [['attention','有委托需要你确认，请查看任务。'],['progress','委托有新进展，请查看任务。'],['done','有委托已完成，请在任务中查看结果。']]) {
    state.agent.delegationAlert={kind,taskId:t.taskId};
    await push();
    await banner.getByText(label,{exact:true}).waitFor();
    assert.doesNotMatch(await banner.innerText(),/陈总|请假|plan-/);
    await click('关闭',banner);
    await page.evaluate(s=>globalThis.pushState(s),state);
    assert.equal(await banner.count(),0,'do not replay the same revision');
  }
  delete state.agent.delegationAlert;
  await shot('delegation-first');
  await click('更换');
  await panel.getByRole('combobox').click();
  await page.getByRole('option').filter({hasText:'产品项目组'}).click();
  await click('重新生成计划');
  await label('确认跟进').waitFor();
  assert.equal(last().chatId,original);
  await click('确认并跟进');
  await label('跟进中').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'confirm',taskId:t.taskId,version:5});
  await stage('first',{draft:'明天提测可以按期进行吗？'});
  await button('重新核对',panel).waitFor();
  assert.equal(await button('更换').count(),0,'confirmed observation cannot be silently retargeted');
  assert.equal(await button('修改委托').count(),0);
  await text.fill('这份旧稿不能发送');
  await stage('first',{draft:'周五提测可以按期进行吗？'});
  await label('查看最新内容').waitFor();
  assert.equal(await button('确认并发送').count(),0);
  await click('查看最新内容');
  assert.equal(await text.inputValue(),'周五提测可以按期进行吗？');
  await text.fill(' ');
  assert.ok(await button('确认并发送').isDisabled());
  const edited='周五提测是否有风险？';
  await text.fill(edited);
  state.connection.sendAvailable=false;await push();
  assert.ok(await button('确认并发送').isDisabled());
  state.connection.sendAvailable=true;await push();
  const prior=mutations.length;
  await button('确认并发送').evaluate(b=>{b.click();b.click();});
  await label('跟进中').waitFor();
  assert.equal(mutations.length,prior+1,'duplicate confirmation is suppressed');
  assert.deepEqual(last(),{method:'tasks.delegate',action:'confirm',taskId:t.taskId,version:8,text:edited});
  await click('暂停跟进');
  await label('已暂停').waitFor();
  await click('恢复跟进');
  await label('首次确认').waitFor();
  await click('暂不发送');
  await label('已暂停').waitFor();
  assert.equal(last().action,'decline');
  state.agent.replySettings.delivery='review';
  t.title='支付改造提测';t.dueAtMs=at(16);t.chatId=extra;
  state.chats[2].name='测试环境支持群';
  state.chats[4].name='支付改造协作群';
  const reason='测试环境由这个群的同事维护，需确认恢复时间。';
  const events=[
    {chatId:original,messageId:'om-delay',author:'周航',text:'测试环境还没好，周五提测估计赶不上。',atMs:at(9,42),clue:true},
    {chatId:original,author:'我 · 青雀代发',text:'主要卡在哪里？现在预计哪天能提测？',atMs:at(9,45)},
    {chatId:'oc_4',messageId:'om-eta',threadId:'omt-retry',author:'陈清',text:'按现在的排期，预计下周二才能提测。',atMs:at(10,8)},
  ];
  t.sourceMessages=[
    {...events[0],text:'这是产品群中的延期原文。'},
    {...events[2],threadId:'omt-other',text:'其他话题中的同标识记录'},
    {...events[2],chatId:original,text:'错误会话的记录'},
    {...events[2],text:'这是协助群中的预计日期原文。'},
  ];
  await stage('expand',{originChatId:original,contacts:[{chatId:original},{chatId:'oc_4',threadId:'omt-retry'}],events,blocker:'测试环境尚未就绪',candidates:[{chatId:extra,reason}],
    summary:'测试环境尚未就绪，提测可能推迟 4 天。原计划未变。',originalDue:'12 月 18 日 周五',estimate:'12 月 22 日 周二',
    draft:'支付改造的测试环境今天能准备好吗？如果来不及，麻烦说下卡在哪里，预计什么时候能用。'});
  await button('暂不联系').waitFor();
  assert.match(await panel.innerText(),/后续消息按全局设置逐条确认/);
  assert.match(await panel.innerText(),/原委托在产品项目组/);
  await label('可能相关 · 未作依据').waitFor();
  assert.match(await panel.innerText(),/12 月 18 日 周五/);
  assert.match(await panel.innerText(),/12 月 22 日 周二/);
  const verifyReason=async()=>{
    const review=el('.delegate-review');
    assert.ok(await review.getByText(reason,{exact:true}).isVisible());
    assert.ok(await review.getByText('测试环境支持群',{exact:true}).isVisible());
    assert.ok(await review.evaluate(el=>{
      const box=el.getBoundingClientRect(), label=el.querySelector('.delegate-reason').getBoundingClientRect();
      const message=el.querySelector('textarea'), body=message.getBoundingClientRect();
      return label.top>=box.top && label.bottom<=body.top && body.bottom<=box.bottom && body.bottom<=innerHeight
        && message.scrollHeight<=message.clientHeight+1;
    }),'contact reason and editable body must share the visible review panel');
  };
  await verifyReason();
  await shot('delegation-expand');
  t.sourceMessages[0].text='已重新核对产品群的延期原文。';
  await click('查看原文');
  await dialog.getByText('已重新核对产品群的延期原文。').waitFor();
  await dialog.getByText('这是协助群中的预计日期原文。').waitFor();
  assert.doesNotMatch(await dialog.innerText(),/其他话题|错误会话/);
  await click('关闭',dialog);
  await dialog.waitFor({state:'hidden'});
  state.preferences.appearance='dark';await push();
  await shot('delegation-dark');
  for (const [width,height] of [[1024,740],[862,678],[390,844],[320,650]]) {
    await page.setViewportSize({width,height});
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
    await verifyReason();
    await shot('delegation-'+width);
    assert.ok(await button('确认并发送').isVisible());
    assert.ok(await button('确认并发送').evaluate(b=>{
      const rect=b.getBoundingClientRect();
      return rect.bottom<=innerHeight && b.contains(document.elementFromPoint(rect.left+rect.width/2,rect.top+rect.height/2));
    }));
  }
  await page.setViewportSize({width:1248,height:868});
  state.preferences.appearance='light';await push();
  const changed='相关会话有变化，请重新核对后再发送。';
  await text.fill('不能把这份临时修改带入新版本');
  await stage('expand',{needsRefresh:true});
  await label(changed).waitFor();
  assert.ok(await button('确认并发送').isDisabled());
  assert.ok(await text.isDisabled());
  const beforeRefresh=mutations.length, refreshVersion=t.informationVersion;
  await click('重新核对',panel);
  await label('进展有变').waitFor();
  await label(changed).waitFor({state:'hidden'});
  assert.equal(await button('确认并发送').count(),0);
  t.chatId=extra;
  await stage('expand',{draft:'根据最新情况，今天可以恢复测试吗？'});
  await button('确认并发送').waitFor();
  assert.equal(await text.inputValue(),'根据最新情况，今天可以恢复测试吗？');
  assert.equal(mutations.length,beforeRefresh+1);
  assert.deepEqual(last(),{method:'tasks.delegate',action:'refresh',taskId:t.taskId,version:refreshVersion});
  await click('暂不联系');
  await label('进展有变').waitFor();
  assert.equal(last().action,'decline');
  assert.equal(t.chatId,original);
  await stage('follow',{draft:'环境的阻塞解决了吗？'});
  await label('需确认追问').waitFor();
  auto();await push();
  assert.equal(last().action,'decline');
  assert.equal(await text.inputValue(),'环境的阻塞解决了吗？');
  rejectNextConfirmation(t.taskId);
  await click('确认并发送');
  await page.getByText(changed,{exact:true}).waitFor();
  await click('重新核对',panel);
  await page.getByText(changed,{exact:true}).waitFor({state:'hidden'});
  await label('进展有变').waitFor();
  await stage('follow',{draft:'根据最新情况，今天可以恢复测试吗？'});
  await page.waitForFunction(()=>document.querySelector('#delegation-message')?.value==='根据最新情况，今天可以恢复测试吗？');
  assert.equal(last().action,'refresh');
  await text.fill('环境的阻塞解决了吗？');
  await click('确认并发送');
  await label('进展有变').waitFor();
  assert.equal(last().text,'环境的阻塞解决了吗？');
  t.question='需要调整原定时间吗？';t.suggestions=['暂不调整','接受变更'];
  await stage('decision');
  await label('等你决定').waitFor();
  assert.equal(await panel.getByRole('combobox',{name:'指定协助对象'}).count(),0);
  assert.equal(await text.inputValue(),'');
  assert.ok(await button('提交并继续跟进').isDisabled());
  await click('暂不调整');
  await click('提交并继续跟进');
  await label('需确认追问').waitFor();
  await button('确认并发送').waitFor();
  assert.equal(await text.inputValue(),'暂时按原排期推进，可以再核对一下吗？');
  assert.equal(last().note,'暂不调整');
  await text.fill('本人已接管，不能带入下一份草稿');
  state.agent.policies[0].takenOver=true;
  t.reason='你已介入，继续观察进展，后续草稿将先交你核对。';
  await stage('waiting',{draft:undefined});
  await label(t.reason).waitFor();
  assert.equal(await button('确认并发送').count(),0);
  state.agent.policies[0].takenOver=false;
  delete t.reason;
  await stage('follow',{draft:'今天可以按期提测吗？'});
  assert.equal(await text.inputValue(),'今天可以按期提测吗？');
  assert.equal(last().action,'answer');
  await stage('waiting',{draft:undefined});
  await label('进展有变').waitFor();
  const helper=panel.getByRole('combobox',{name:'指定协助对象'});
  state.chats[2].chatMode='topic';
  delete t.suggestions;
  t.question='有两位同名同事，请指定协助排查环境的人。';
  await stage('decision',{kind:'coordinate',canSelectContact:true});
  await helper.click();
  const options=page.getByRole('option');
  await options.first().waitFor();
  assert.equal(await options.count(),2,'exclude all existing contacts and topic-only groups');
  assert.match(await options.first().innerText(),/陈清 · oc_1/);
  await options.filter({hasText:'陈清 · oc_3'}).click();
  assert.ok(await button('提交并继续跟进').isDisabled());
  const decision='请这位同事一起核对环境。';
  await text.fill(decision);
  state.agent.policies[3].actions=['follow_up'];await push();
  await label('指定的协助对象已不可用，请更换或取消指定。').waitFor();
  assert.ok(await button('提交并继续跟进').isDisabled());
  await click('取消指定协助对象');
  await helper.click();
  await options.first().waitFor();
  assert.equal(await options.count(),1);
  await options.first().click();
  await shot('delegation-contact');
  const decisionVersion=t.informationVersion, beforeDecision=mutations.length;
  await click('提交并继续跟进');
  await button('暂不联系').waitFor();
  assert.equal(mutations.length,beforeDecision+1);
  assert.deepEqual(last(),{method:'tasks.delegate',action:'answer',taskId:t.taskId,version:decisionVersion,note:decision,chatId:person});
  assert.equal(await text.inputValue(),'请问今天能协助核对环境吗？');
  await click('暂不联系');
  await label('进展有变').waitFor();
  state.agent.policies[3].actions=['reply','follow_up'];delete state.chats[2].chatMode;
  await stage('unknown',{canRecheck:true});
  await label('待核对结果').waitFor();
  assert.equal(await button('标记完成',panel).count(),0);
  assert.equal(await button('确认并发送').count(),0);
  assert.equal(await button('恢复跟进').count(),0);
  state.agent.enabled=false;await push();
  assert.ok(await button('核对已有结果').isDisabled());
  state.agent.enabled=true;await push();
  await click('核对已有结果');
  await label('已完成').waitFor();
  assert.doesNotMatch(await panel.innerText(),/当前阻塞/);
  assert.equal(last().action,'recheck');
  t.completionCriteria='支付改造已提测';
  t.question='现有消息还不足以确认办妥。要继续核实，还是由你验收？';
  await stage('decision');
  await label(t.question).waitFor();
  const beforeAcceptance=mutations.length, acceptanceVersion=t.informationVersion;
  assert.ok(await button('提交并继续跟进',panel).isDisabled());
  assert.equal(await button('标记完成',panel).count(),1);
  await shot('delegation-acceptance');
  await click('标记完成',panel);
  await dialog.getByText(t.completionCriteria,{exact:true}).waitFor();
  await click('返回',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.equal(mutations.length,beforeAcceptance);
  await click('标记完成',panel);
  await click('确认完成',dialog);
  await dialog.waitFor({state:'hidden'});
  await label('已完成').waitFor();
  assert.equal(mutations.length,beforeAcceptance+1);
  assert.deepEqual(last(),{method:'tasks.delegate',action:'complete',taskId:t.taskId,version:acceptanceVersion});
  await stage('manual',{summary:'主管已同意，仍需本人提交正式申请。'});
  await click('转为本机待办');
  await el('.vt .hero h2').getByText('提交正式申请').waitFor();
  assert.equal(last().action,'personal');
  await click('交给青雀',el('.foot'));
  await text.fill('帮我跟进正式申请的审批情况。');
  await click('生成计划');
  await label('正在拟定计划').waitFor();
  assert.equal(last().sourceTaskId,work.at(-2).taskId);
  assert.equal(work.at(-2).status,'waiting_information');
  await click('取消委托');
  await click('确认取消任务',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.equal(last().action,'cancel');
  const suggestion={suggestionId:'target',chatId:original,messageId:'om-suggest',title:'项目评审待确认',reason:'已到约定时间',instruction:'帮我问一下评审安排。',atMs:at(10)};
  state.agent.delegationSuggestions=[suggestion,{...suggestion,suggestionId:'dismiss'}];
  await push();await tab('todo');
  await el('.delegate-suggestions summary').click();
  await button('忽略').last().click();
  await page.waitForFunction(()=>document.querySelectorAll('.delegate-suggestions article').length===1);
  assert.equal(last().action,'dismiss');
  const count=mutations.length;
  await click('采纳建议');
  assert.equal(await text.inputValue(),suggestion.instruction);
  assert.equal(mutations.length,count,'adoption opens an editable draft only');
  await click('生成计划');
  await label('待选对象').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction:suggestion.instruction,suggestionId:'target'});
  await el('.delegate-candidates button').filter({hasText:'发布议题'}).click();
  assert.equal(await el('.delegate-candidates button[aria-pressed=true]').count(),1);
  await click('重新生成计划');
  await label('首次确认').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction:suggestion.instruction,chatId:original,
    taskId:work.at(-1).taskId,version:1,messageId:'om-release'});
  await click('修改委托');
  await text.fill('帮我查看本周发布安排。');
  await click('生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction:'帮我查看本周发布安排。',taskId:work.at(-1).taskId,version:2});
  state.agent.delegationSuggestions=[];
  state.agent.focus={version:'1',count:1,rules:[{chatId:original,active:true,count:1}]};
  Object.assign(state.agent.policies[2],{actions:['search_documents'],documentIds:['doc-synthetic']});
  Object.assign(state.agent.policies[4],{actions:['calendar_read','calendar_create','calendar_invite'],calendarId:'calendar-synthetic'});
  await push();
  const enter=()=>el('.vs-nav-item[href="#/conversations"]').click();
  await enter();
  await page.getByLabel('搜索联系人或群聊').fill('产品项目组');
  await el('.vc .msg').filter({hasText:'周五提测暂时有风险'}).hover();
  await click('从此消息加入任务');
  await click('交给青雀',dialog);
  await panel.getByText('周五提测暂时有风险，请和我核对。').waitFor();
  assert.equal(await text.inputValue(),'','peer content is context, never an owner instruction');
  assert.equal(await button('查资料或安排日程').count(),0,'a message source is not a blank composer');
  assert.ok(page.url().endsWith('#/tasks'),'no context in history');
  await text.fill('帮我确认原因和新排期。');
  await click('生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction:'帮我确认原因和新排期。',messageId:'om-source',chatId:original});
  await enter();
  await click('关注');
  await click('更多',el('.focus-feed'));
  await page.getByRole('menuitem',{name:'交给青雀'}).click();
  await panel.getByText('评审亟需跟进').waitFor();
  await text.fill('帮我跟进评审时间。');
  await click('生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',instruction:'帮我跟进评审时间。',focusItemId:'focus-source',chatId:original});
  const other=work.at(-1);
  other.question='你想跟进哪一场评审？';
  other.chatId='';
  advance(other,'clarify',{candidates:[]});
  await next();
  await label('待补充信息').waitFor();
  assert.ok(await button('重新生成计划').isDisabled());
  await panel.getByLabel('补充委托信息').fill('客户端评审。');
  await click('重新生成计划');
  await label('正在拟定计划').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'plan',taskId:other.taskId,version:2,instruction:'帮我跟进评审时间。\n客户端评审。'});
  advance(other,'failed',{confirmed:false});
  await next();
  await label('未完成').waitFor();
  assert.ok(await button('修改委托').isVisible());
  assert.ok(await button('恢复跟进').isVisible());
  assert.equal(await button('标记完成',panel).count(),0);
  advance(other,'unknown',{canRecheck:false});
  await next();
  await label('平台未返回消息标识，请在原会话核实。本次不会补发。').waitFor();
  assert.ok(await button('核对已有结果').isDisabled());
  await click('已自行核实，归档');
  assert.equal(last().action,'plan');
  await dialog.getByText(/不会将消息记为已送达/).waitFor();
  await click('返回',dialog);
  await dialog.waitFor({state:'hidden'});
  await click('已自行核实，归档');
  await click('确认归档',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(last(),{method:'tasks.delegate',action:'archive',taskId:other.taskId,version:5});
  await label('已归档').waitFor();
  await label('本人已自行核实并归档，平台发送结果仍未知。').waitFor();
  assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true');
  assert.equal(await button('确认并发送').count(),0);
  assert.ok(!mutations.some(m=>m.method==='tasks.create'));
  const beforeTask=mutations.length;
  await click('交给青雀',el('.head'));
  await button('查资料或安排日程').waitFor();
  await text.fill('我要跟进评审');
  assert.equal(await button('查资料或安排日程').count(),0);
  await text.fill('');
  await click('查资料或安排日程');
  await dialog.getByText(/已授权的日程和邀请可能直接创建/).waitFor();
  assert.equal(await dialog.getByRole('group',{name:'由谁跟进'}).count(),0);
  const taskSubmit=button('确认创建任务',dialog);
  const chat=dialog.getByRole('combobox');
  assert.ok(await taskSubmit.isDisabled());
  await chat.click();
  const list=page.getByRole('option');
  await list.first().waitFor();
  assert.equal(await list.count(),2);
  await list.filter({hasText:'查找指定资料'}).click();
  await dialog.getByText('允许查找指定资料').waitFor();
  const title='核对下周评审空档', instructionText='查询下周二下午的日历空闲时段。', criteria='列出可用的半小时时段。';
  await dialog.getByLabel('任务标题').fill(title);
  await dialog.getByLabel('具体要求').fill(instructionText);
  assert.ok(await taskSubmit.isDisabled());
  await dialog.getByLabel('完成条件').fill(criteria);
  assert.ok(await taskSubmit.isEnabled());
  state.agent.policies[2].revoked=true;await push();
  await dialog.getByText('会话授权已变化，请重新选择并核对。').waitFor();
  assert.ok(await taskSubmit.isDisabled());
  await chat.click();
  await list.filter({hasText:'创建日程'}).click();
  await dialog.getByText(/允许读取指定日历空闲/).waitFor();
  assert.equal(mutations.length,beforeTask,'selecting and typing do not create a task');
  await shot('delegation-resources');
  await taskSubmit.click();
  await dialog.waitFor({state:'hidden'});
  await el('.vt .hero h2').getByText(title).waitFor();
  assert.equal(mutations.length,beforeTask+1);
  assert.deepEqual(last(),{method:'tasks.create',title,chatId:'oc_4',instruction:instructionText,completionCriteria:criteria,dueAtMs:null});
}
