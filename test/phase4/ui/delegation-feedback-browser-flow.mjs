// A synthetic notification in the real Vue workspace. The fixture supplies
// classified observations, never raw transcripts to the paged task list.
// Matching and evidence are exercised separately by the Rust service tests.
import assert from 'node:assert/strict';

const taskId='vesivo-notice', title='通知 Vesivo 新版本可更新', chatId='oc_1';
const draft='Vesivo 1.2.16 已发布，可以更新了。';
const request='请核实新版使用是否正常，有问题先告诉我。';
const follow='Vesivo 更新后使用正常吗？';

function record(t,id,text,atMs,me=false) {
  const author=me?'我 · 青雀代发':'陈清';
  t.delegation.events.push({chatId,messageId:id,author,text,atMs,...(!me && {feedback:true})});
  t.sourceMessages.push({chatId,messageId:id,text,createTimeMs:atMs,senderName:author,source:me?'self':'peer',msgType:'text'});
}

export function feedbackMutation({work,task,agent,request:r,receipt}) {
  if (r.taskId!==taskId) return false;
  const t=work.find(row=>row.taskId===taskId);
  const d=t.delegation;
  assert.equal(r.version,t.informationVersion);
  receipt.taskId=taskId;
  if (r.action==='confirm') {
    assert.equal(d.stage,'first');
    assert.equal(r.text,draft);
    t.informationVersion++;
    t.status='completed';
    t.result={evidence:{confirmedBy:'platform_readback',confirmedAtMs:t.updatedAtMs}};
    Object.assign(d,{stage:'completed',confirmed:true,draft:undefined,contacts:[{chatId}],events:[],
      summary:'已通知对方，发送结果已核对。',feedback:{canReview:true,unread:false}});
    record(t,'om-version',draft,t.updatedAtMs,true);
  } else {
    assert.equal(d.stage,'completed');
    if (r.action==='readFeedback') {
      assert.ok(d.feedback.unread);
      d.feedback.unread=false;
      t.informationVersion++;
    } else if (r.action==='reviewFeedback') {
      assert.ok(d.feedback.canReview && !d.feedback.pending);
      d.feedback.pending=true;
      t.informationVersion++;
    } else if (r.action==='continue') {
      assert.equal(r.note,request);
      receipt.taskId='vesivo-follow';
      work.push(task(receipt.taskId,'核实升级后的使用情况',1,r.note,null,{...agent,
        informationVersion:1,businessKey:'delegate:vesivo-follow',status:'waiting_owner',
        delegation:{originChatId:chatId,kind:'ask',stage:'first',confirmed:false,draft:follow,plan:'等对方答复后汇报。'}}));
    } else assert.fail('unexpected notification action '+r.action);
  }
  return true;
}

export async function delegationFeedbackFlow({page,state,task,agent,work,mutations,push,at,el,button,click,tab,shot,dialog}) {
  const panel=el('.delegation'), history=panel.locator('.delegate-history');
  const visible=value=>panel.getByText(value,{exact:true}).waitFor();
  const badge=el('[data-tab="done"][aria-description="1 项新反馈"]');
  const next=async()=>{state.agent.workVersion++;await push();};
  const start=mutations.length;
  if (await button('关闭提示').isVisible()) await click('关闭提示');
  const writes=(count,expected)=>{
    assert.equal(mutations.length,start+count);
    assert.deepEqual(mutations.at(-1),{method:'tasks.delegate',taskId,...expected});
  };
  const t=task(taskId,title,1,'通知陈清更新 Vesivo 1.2.16。',null,{...agent,status:'waiting_owner',
    businessKey:'delegate:'+taskId,informationVersion:1,createdAtMs:at(18,1,-14),updatedAtMs:at(18,2,-14),
    completionCriteria:'已核实通知发出。',sourceMessages:[],
    delegation:{stage:'first',kind:'notify',originChatId:chatId,plan:'发送新版通知。',confirmed:false,draft}});
  work.push(t);
  state.agent.replySettings={scope:'both',delivery:'auto'};
  await next();await tab('confirm');
  await click('查看 '+title);
  await visible('首次确认');
  assert.match(await panel.innerText(),/不主动催促/);
  assert.equal(mutations.length,start);
  await click('确认并发送',panel);
  await visible('已完成');
  await visible(draft);
  await visible('已通知对方，暂未发现可确认的反馈。');
  writes(1,{action:'confirm',version:1,text:draft});
  assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true');

  // The intervening incident is newer, in the same chat, and has no place
  // in this task's summary or evidence. The first feedback is four days late.
  const urgent='线上支付异常，请先看一下服务日志。';
  const unrelated=task('payment','核对支付故障恢复情况',1,urgent,null,{status:'completed',createdAtMs:at(18,3,-14),updatedAtMs:at(18,30,-14)});
  work.push(unrelated);
  state.chats[1].activity={kind:'message',atMs:at(18,3,-14),id:'payment',preview:urgent};
  await next();
  await button('查看 '+unrelated.title).waitFor();
  await visible(draft);
  assert.equal(await history.locator('li').count(),1);
  assert.equal(await button('标记已读').count(),0);
  const feedback=async(id,text,time,status,summary,kind)=>{
    t.informationVersion++;
    record(t,id,text,time);
    t.delegation.feedback={state:status,summary,atMs:time,canReview:true,unread:true};
    state.agent.delegationAlert={kind,taskId,feedback:true};
    await next();
    delete state.agent.delegationAlert;
    const notice=el('.vs-notice-banner');
    await notice.getByText(kind==='attention'?'委托反馈需要你处理，请到任务中查看。':'已完成的委托有新反馈，请到任务中查看。',{exact:true}).waitFor();
    assert.doesNotMatch(await notice.innerText(),/Vesivo|陈清|支付|安装失败/);
    await click('关闭',notice);
    await visible(summary);
    await visible(text);
    assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true');
    assert.equal(await badge.count(),1);
    assert.equal(await el('.vt .feed .task strong').first().innerText(),title);
    assert.match(await el('.vt .feed .group').first().innerText(),/新反馈/);
    assert.ok(!(await el('.vt .feed').innerText()).includes(summary));
    assert.ok(!(await panel.innerText()).includes(urgent));
  };
  const later='对了，那个新版我稍后再更新。';
  const planned='对方说明了后续安排，尚未确认完成。“'+later+'”';
  await feedback('om-later',later,at(19,20,-10),'planned',planned,'progress');
  await visible('青雀总结');
  assert.equal(mutations.length,start+1,'reading new feedback never sends or marks it read');
  await click('标记已读',panel);
  await button('标记已读',panel).waitFor({state:'hidden'});
  writes(2,{action:'readFeedback',version:3});
  assert.equal(await badge.count(),0);
  assert.equal(await el('.vt .feed .task strong').first().innerText(),unrelated.title);
  await visible(planned);

  const failure='Vesivo 1.2.16 安装失败，报错说磁盘空间不足。';
  const blocked='对方遇到问题，请查看原会话。“'+failure+'”';
  await feedback('om-failure',failure,at(10,9,-3),'blocked',blocked,'attention');
  assert.ok(!(await panel.innerText()).includes(planned));
  await el('.vt .feed .task').first().getByText('需处理',{exact:true}).waitFor();
  await shot('delegation-feedback');
  state.preferences.appearance='dark';await push();
  await el('html[data-vs-theme="dark"]').waitFor();
  await shot('delegation-feedback-dark');
  state.preferences.appearance='light';await push();
  await el('html[data-vs-theme="light"]').waitFor();
  await click('查看原文',panel);
  await dialog.getByText(failure,{exact:true}).waitFor();
  assert.ok(!(await dialog.innerText()).includes(urgent));
  // Revocation alone changes neither the work version nor task revision.
  state.agent.policies[1].revoked=true;await push();
  await dialog.waitFor({state:'hidden'});
  await history.waitFor({state:'hidden'});
  for (const value of [failure,blocked]) assert.ok(!(await page.locator('body').innerText()).includes(value));
  for (const action of ['补查历史反馈','继续跟进']) assert.ok(await button(action,panel).isDisabled());
  state.agent.policies[1].revoked=false;await push();
  await visible(blocked);
  const review=async(label,count)=>{
    const version=t.informationVersion;
    await button(label,panel).evaluate(b=>{b.click();b.click();});
    await button('正在补查…',panel).waitFor();
    assert.ok(await button('正在补查…',panel).isDisabled());
    await el('.snack').getByText('已安排补查，不会发送消息。',{exact:true}).waitFor();
    await click('关闭提示');
    writes(count,{action:'reviewFeedback',version});
  };
  await review('补查历史反馈',3);
  Object.assign(t.delegation.feedback,{pending:false,more:true});
  t.informationVersion++;await next();
  await button('继续补查',panel).waitFor();
  await review('继续补查',4);
  Object.assign(t.delegation.feedback,{pending:false,more:false,error:true});
  t.informationVersion++;await next();
  await button('补查历史反馈',panel).waitFor();
  await visible('部分反馈未能核对，请补查重试。');
  await visible(blocked);

  for (const width of [320,390]) {
    await page.setViewportSize({width,height:844});
    await shot(width===320?'delegation-feedback-320':'delegation-feedback-narrow');
    assert.ok(await button('继续跟进',panel).evaluate(b=>{
      const box=b.getBoundingClientRect();
      return box.right<=innerWidth && box.bottom<=innerHeight && b.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2));
    }));
  }
  const note=dialog.getByRole('textbox',{name:'跟进要求'});
  await click('继续跟进',panel);
  await note.fill('帮我问问磁盘还剩多少空间。');
  // A correction arrives while composing, invalidating the old request.
  const success='清理过磁盘之后，Vesivo 1.2.16 安装成功了。';
  const resolved='对方反馈了实际结果。“'+success+'”';
  await feedback('om-recovered',success,at(14,35,-1),'reported',resolved,'progress');
  await dialog.waitFor({state:'hidden'});
  assert.ok(!(await panel.innerText()).includes(blocked));
  assert.equal(await history.locator('li').count(),4);
  assert.equal(mutations.length,start+4);
  await page.setViewportSize({width:1248,height:868});
  await shot('delegation-feedback-resolved');
  await page.setViewportSize({width:390,height:844});
  await click('继续跟进',panel);
  assert.equal(await note.inputValue(),'');
  assert.ok(await button('生成计划',dialog).isDisabled());
  await note.fill(request);
  await shot('delegation-continue-narrow');
  const version=t.informationVersion;
  await click('生成计划',dialog);
  await dialog.waitFor({state:'hidden'});
  await visible('首次确认');
  assert.equal(await panel.getByLabel('首条消息').inputValue(),follow);
  writes(5,{action:'continue',version,note:request});
  assert.equal(t.status,'completed');
  assert.equal(t.delegation.feedback.summary,resolved);
  assert.equal(await el('[data-tab="confirm"]').getAttribute('aria-pressed'),'true');
  await page.setViewportSize({width:1248,height:868});

  // In a coordinated task the helper's continued access must not keep the
  // original recipient's evidence visible. Return the old detail deliberately
  // so the UI has to discard it when either authorization boundary changes.
  const helper='项目组已安排复测。', answer='在线文档里的时间有冲突，能再核实一下吗？';
  const question='对方提出了问题，请查看原会话。“'+answer+'”';
  const multi=task('coordinated','核实复测排期',1,'协调项目组安排复测。',null,{...agent,
    status:'completed',businessKey:'delegate:coordinated',informationVersion:5,
    sourceMessages:[{chatId:'oc_0',messageId:'om-help',text:helper,createTimeMs:at(9),source:'peer',msgType:'text'}],
    delegation:{stage:'completed',kind:'coordinate',originChatId:chatId,contacts:[{chatId},{chatId:'oc_0'}],
      events:[{chatId:'oc_0',messageId:'om-help',text:helper,atMs:at(9),author:'周航'}],
      feedback:{canReview:true,unread:true,state:'question',atMs:at(10),summary:question}}});
  record(multi,'om-question',answer,at(10));
  work.push(multi);await next();await tab('done');
  await click('查看 '+multi.title);
  await visible(question);
  await visible(helper);
  await click('查看原文',panel);
  await dialog.getByText(answer,{exact:true}).waitFor();
  multi.delegation.feedback.canReview=false;await next();
  await dialog.waitFor({state:'hidden'});
  await visible(helper);
  for (const value of [question,answer]) assert.ok(!(await panel.innerText()).includes(value));
  multi.delegation.feedback.canReview=true;await next();
  await visible(question);
  await click('查看原文',panel);
  await dialog.getByText(answer,{exact:true}).waitFor();
  state.agent.policies[1].revoked=true;await push();
  await dialog.waitFor({state:'hidden'});
  await visible(helper);
  await click('查看原文',panel);
  await dialog.getByText(helper,{exact:true}).waitFor();
  for (const value of [question,answer]) assert.ok(!(await page.locator('body').innerText()).includes(value));
  await click('关闭',dialog);
  await dialog.waitFor({state:'hidden'});
  state.agent.policies[1].revoked=false;await push();
  // A reply with no version remains a clue on a different release.
  const uncertain=task('version-two','通知 Vesivo 1.2.17 发布',1,'通知陈清更新 1.2.17。',null,
    {...agent,status:'completed',businessKey:'delegate:version-two',informationVersion:2,sourceMessages:[],
      delegation:{stage:'completed',kind:'notify',originChatId:chatId,contacts:[{chatId}],events:[],
        feedback:{canReview:true,unread:true,state:'clue',atMs:at(12)}}});
  record(uncertain,'om-new','Vesivo 1.2.17 现在可以更新了。',at(11),true);
  record(uncertain,'om-ambiguous','昨天说的那版我弄好了。',at(12));
  uncertain.delegation.events.at(-1).clue=true;
  work.push(uncertain);await next();
  await click('查看 '+uncertain.title);
  await visible('有可能相关的消息，尚未用作结论依据。');
  await visible('可能相关 · 未作依据');
  assert.doesNotMatch(await panel.innerText(),/已反馈结果|确认完成更新|安装成功/);
  assert.equal(mutations.length,start+5,'display and revocation cause no mutation');
}
