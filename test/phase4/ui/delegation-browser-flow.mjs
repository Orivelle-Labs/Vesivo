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
    advance(t,r.suggestionId?'clarify':r.messageId==='om-release'?'first':'planning',
      {plan:'等待主管明确答复。今天 15:00 仍未回复，就提醒一次。',candidates,confirmed:false,...(r.messageId==='om-release'?{draft:'周五发布安排确定了吗？'}:{})});
  } else if (r.action==='confirm') {
    if (t.delegation.stage==='observe') assert.ok(!('text' in r));
    else assert.ok(r.text?.trim());
    advance(t,'waiting',{draft:undefined,confirmed:true});
  } else if (r.action==='decline' && t.delegation.stage==='expand') {
    t.chatId=t.delegation.originChatId;
    advance(t,'waiting',{draft:undefined});
  } else if (r.action==='decline' || r.action==='pause') advance(t,'paused');
  else if (r.action==='resume') advance(t,'first',{draft});
  else if (r.action==='answer') advance(t,'waiting');
  else if (r.action==='complete' || r.action==='recheck') advance(t,'completed');
  else if (r.action==='cancel') t.status='cancelled';
  else if (r.action==='personal') {
    advance(t,'completed',{summary:'已转为个人待办，仍需本人办理。'});
    t=task('owner-'+work.length,'提交正式申请',1,'提交飞书申请',null);
    work.push(t);
  } else throw Error('unexpected delegation action '+r.action);
  receipt.taskId=t.taskId;
}

export async function delegationFlow({page,state,work,mutations,push,at,el,button,click,tab,shot,dialog}) {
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
  assert.equal(await text.inputValue(),draft);
  assert.match(await panel.innerText(),/（由 Vesivo 代回复）/);
  assert.match(await panel.innerText(),/按全局设置自动发送/);
  assert.equal(mutations.length,initial+2,'automatic global delivery does not release the first draft');
  await shot('delegation-first');
  await click('更换');
  await panel.getByRole('combobox').click();
  await page.getByRole('option').filter({hasText:'产品项目组'}).click();
  await click('重新生成计划');
  await label('正在拟定计划').waitFor();
  assert.equal(last().chatId,original);
  await stage('observe',{draft:undefined});
  await click('确认并跟进');
  await label('跟进中').waitFor();
  assert.deepEqual(last(),{method:'tasks.delegate',action:'confirm',taskId:t.taskId,version:6});
  await stage('first',{draft:'明天提测可以按期进行吗？'});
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
  assert.deepEqual(last(),{method:'tasks.delegate',action:'confirm',taskId:t.taskId,version:9,text:edited});
  await click('暂停跟进');
  await label('已暂停').waitFor();
  await click('恢复跟进');
  await label('首次确认').waitFor();
  await click('暂不发送');
  await label('已暂停').waitFor();
  assert.equal(last().action,'decline');
  state.agent.replySettings.delivery='review';
  t.title='支付改造提测';t.dueAtMs=at(16);t.chatId=extra;
  const events=[
    {chatId:original,messageId:'om-delay',author:'周航',text:'测试环境还没好，周五提测估计赶不上。',atMs:at(9,42),clue:true},
    {chatId:original,author:'青雀',text:'主要卡在哪里？现在预计哪天能提测？',atMs:at(9,45)},
    {chatId:extra,messageId:'om-eta',threadId:'omt-retry',author:'陈清',text:'按现在的排期，预计下周二才能提测。',atMs:at(10,8)},
  ];
  t.sourceMessages=[
    {...events[0],text:'这是产品群中的延期原文。'},
    {...events[2],threadId:'omt-other',text:'其他话题中的同标识记录'},
    {...events[2],chatId:original,text:'错误会话的记录'},
    {...events[2],text:'这是协助群中的预计日期原文。'},
  ];
  await stage('expand',{originChatId:original,contacts:[{chatId:original}],events,blocker:'测试环境尚未就绪',
    summary:'测试环境尚未就绪，提测可能推迟 4 天。原计划未变。',originalDue:'12 月 18 日 周五',estimate:'12 月 22 日 周二',
    draft:'支付改造的测试环境今天能准备好吗？如果来不及，麻烦说下卡在哪里，预计什么时候能用。'});
  await button('暂不联系').waitFor();
  assert.match(await panel.innerText(),/后续消息按全局设置逐条确认/);
  assert.match(await panel.innerText(),/原委托在产品项目组/);
  await label('可能相关 · 未作依据').waitFor();
  assert.match(await panel.innerText(),/12 月 18 日 周五/);
  assert.match(await panel.innerText(),/12 月 22 日 周二/);
  await shot('delegation-expand');
  await click('查看原文');
  await dialog.getByText('这是产品群中的延期原文。').waitFor();
  await dialog.getByText('这是协助群中的预计日期原文。').waitFor();
  assert.doesNotMatch(await dialog.innerText(),/其他话题|错误会话/);
  await click('关闭',dialog);
  await dialog.waitFor({state:'hidden'});
  state.preferences.appearance='dark';await push();
  await shot('delegation-dark');
  for (const [width,height] of [[1024,740],[862,678],[390,844],[320,650]]) {
    await page.setViewportSize({width,height});
    await shot('delegation-'+width);
    assert.ok(await button('确认并发送').isVisible());
    assert.ok(await button('确认并发送').evaluate(b=>b.getBoundingClientRect().bottom<=innerHeight));
  }
  await page.setViewportSize({width:1248,height:868});
  state.preferences.appearance='light';await push();
  await click('暂不联系');
  await label('进展有变').waitFor();
  assert.equal(last().action,'decline');
  assert.equal(t.chatId,original);
  await stage('follow',{draft:'环境的阻塞解决了吗？'});
  await label('需确认追问').waitFor();
  auto();await push();
  assert.equal(last().action,'decline');
  assert.equal(await text.inputValue(),'环境的阻塞解决了吗？');
  await click('确认并发送');
  await label('进展有变').waitFor();
  assert.equal(last().text,'环境的阻塞解决了吗？');
  t.question='需要调整原定时间吗？';t.suggestions=['暂不调整','接受变更'];
  await stage('decision');
  await label('等你决定').waitFor();
  assert.equal(await text.inputValue(),'');
  assert.ok(await button('提交并继续跟进').isDisabled());
  await click('暂不调整');
  await click('提交并继续跟进');
  await label('进展有变').waitFor();
  assert.equal(last().note,'暂不调整');
  await stage('unknown');
  await label('待核对结果').waitFor();
  assert.equal(await button('确认并发送').count(),0);
  assert.equal(await button('恢复跟进').count(),0);
  await click('核对已有结果');
  await label('已完成').waitFor();
  assert.equal(last().action,'recheck');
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
  await push();
  const enter=()=>el('.vs-nav-item[href="#/conversations"]').click();
  await enter();
  await page.getByLabel('搜索联系人或群聊').fill('产品项目组');
  await el('.vc .msg').filter({hasText:'周五提测暂时有风险'}).hover();
  await click('从此消息加入任务');
  await click('交给青雀',dialog);
  await panel.getByText('周五提测暂时有风险，请和我核对。').waitFor();
  assert.equal(await text.inputValue(),'','peer content is context, never an owner instruction');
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
  assert.ok(!mutations.some(m=>m.method==='tasks.create'));
}
