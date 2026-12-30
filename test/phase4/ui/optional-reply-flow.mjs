import assert from 'node:assert/strict';
import { join } from 'node:path';

// The archived JS worker predates decision branches. Simulate the Rust
// projection, including an old task that still has the original p wrappers.
export function optionalReplyFixture(page, work, initial, id) {
  const state=structuredClone(initial);
  const task=state.agent.tasks.find(t=>t.taskId===id);
  const chat=state.chats.find(c=>c.chatId===task.chatId);
  const lines=['春季新品内购，欢迎大家来看看！ @所有人',
    '本次包含背包、运动毛巾和水杯，名额有限，按需选购。',
    '确认收货后请填写体验反馈。 https://team.feishu.cn/wiki/Example123?from=from_copylink'];
  chat.name='北京福利内购群';
  const second={...chat,chatId:'oc_other_notice',name:'杭州福利内购群'};
  state.chats.push(second);
  state.agent.policies.push({...state.agent.policies.find(p=>p.chatId===chat.chatId),
    chatId:second.chatId,policyId:'second-policy'});
  Object.assign(task,{taskId:'optional',businessKey:'inbox:optional',ownerReview:'skip',
    status:'waiting_owner',informationVersion:5,source:{type:'message',messageIds:['om_offer']},
    incoming:lines.map(s=>'<p>'+s+'</p>').join(''),mentionsAll:true,pendingCalls:[]});
  const other={...task,chatId:second.chatId,taskId:'optional2',businessKey:'inbox:optional2',
    source:{type:'message',messageIds:['om_offer2']},incoming:lines.join('\n'),updatedAtMs:task.updatedAtMs-1};
  Object.assign(state.agent,{tasks:[task,other],approvals:[]});
  const actions=[];
  function reply({method,params}) {
    if (method==='snapshot') return state;
    if (method==='tasks.inbox') {
      if (!actions.length) {
        assert.deepEqual(params,{taskId:task.taskId,version:6,action:'answer',note:'不参加'});
        delete task.question;
        delete task.suggestions;
        Object.assign(task,{status:'queued',renewedAtMs:task.updatedAtMs,informationVersion:7});
      } else {
        assert.deepEqual(params,{taskId:task.taskId,version:8,action:'dismiss',note:''});
        Object.assign(task,{status:'cancelled',reason:'本人确认无需处理',informationVersion:9});
      }
      actions.push(params);
      return state;
    }
  }
  async function check() {
    const inbox=page.locator('.vo .inbox'), dialog=page.getByRole('dialog');
    const publish=()=>page.evaluate(s=>globalThis.pushState(s),state);
    const button=(root,name)=>root.getByRole('button',{name,exact:true});
    const capture=async name=>{
      await page.mouse.move(0,0);
      await page.screenshot({path:join(work,name+'.png'),animations:'disabled'});
    };
    await publish();
    const row=inbox.locator('.con').filter({hasText:chat.name});
    await row.locator('.trigger').waitFor();
    const summaries=await inbox.locator('.trigger .summary').allTextContents();
    assert.deepEqual(summaries,[lines.join(' '),lines.join(' ')]);
    if (await row.locator('.trigger').getAttribute('aria-expanded')!=='true') await row.locator('.trigger').click();
    await button(row,'确认无需回复').waitFor();
    await capture('group-announcements');
    await button(row,'查看详情').click();
    const excerpt=dialog.locator('.vo-review > .vs-preserve-text');
    assert.equal(await excerpt.innerText(),lines.join('\n'));
    assert.equal(await excerpt.locator('.at').innerText(),'@所有人');
    await capture('group-paragraphs');
    await button(dialog,'关闭').click();
    await dialog.waitFor({state:'hidden'});
    // A different request where only a participant should reply.
    delete task.ownerReview;
    Object.assign(task,{incoming:'<p>周五的线下活动还剩几个位置。 @所有人</p><p>确定参加的同事请在群里报名。</p>',
      question:'周五的活动你参加吗？',suggestions:['参加','不参加'],
      canReconsiderReply:true,informationVersion:6});
    await publish();
    await button(row,'处理来信').click();
    await button(dialog,'不参加').waitFor();
    assert.deepEqual(await dialog.locator('.directions button').allInnerTexts(),['参加','不参加','其他']);
    assert.equal(await button(dialog,'无需回复').count(),1);
    assert.equal(await dialog.getByText('只在需要回复时起草，确认后发送').count(),1);
    await capture('optional-decision');
    await button(dialog,'其他').click();
    await button(dialog,'提交决定').waitFor();
    assert.equal(await button(dialog,'提交决定').isDisabled(),true);
    assert.deepEqual(actions,[]);
    await button(dialog,'不参加').click();
    await dialog.getByText('等待判断是否需要回复，尚未发送。',{exact:true}).waitFor();
    assert.equal(actions.length,1);
    assert.equal(await button(dialog,'确认无需回复').count(),0);
    delete task.renewedAtMs;
    delete task.canReconsiderReply;
    Object.assign(task,{status:'waiting_owner',ownerReview:'skip',informationVersion:8});
    await publish();
    await dialog.getByText('青雀建议无需回复。',{exact:true}).waitFor();
    assert.equal(await button(dialog,'确认发送').count(),0);
    assert.equal(await button(dialog,'起草回复').count(),1);
    assert.equal(await button(dialog,'确认无需回复').count(),1);
    await capture('optional-confirmation');
    await button(dialog,'补充要点').click();
    await button(dialog,'取消补充').click();
    assert.equal(actions.length,1);
    await button(dialog,'确认无需回复').click();
    await row.waitFor({state:'detached'});
    assert.deepEqual(actions.map(a=>a.action),['answer','dismiss']);
    assert.equal(await inbox.locator('.con').filter({hasText:second.name}).count(),1);
  }
  return {reply,check};
}
