import assert from 'node:assert/strict';
import { join } from 'node:path';

// Only the native worker supports personal handling. Drive the production
// UI with that projection and verify exactly which clicks initiate writes.
export function humanHandlingFixture(page,work,initial,id) {
  const state=structuredClone(initial);
  const task=state.agent.tasks.find(t=>t.taskId===id);
  const approval=state.agent.approvals.find(a=>a.taskId===id && a.status==='pending');
  const humanHandling={kind:'ownerVerification',necessity:'required',summary:'去现场核对样机编号',
    reason:'编号只印在机身背面，需要你查看实物。'};
  const note='问清楚样机放在哪里', text='样机放在哪儿？';
  Object.assign(task,{taskId:'human-item',businessKey:'inbox:human-item',ownerReview:'human',humanHandling,
    informationVersion:4,mentionsAll:false,incoming:'能帮我到现场看一下样机背面的编号吗？',
    source:{type:'message',messageIds:['om_onsite']},pendingCalls:[]});
  Object.assign(state.agent,{replySettings:{scope:'both',delivery:'auto'},tasks:[task],approvals:[]});
  const messages=[{messageId:'om_onsite',chatId:task.chatId,msgType:'text',senderName:'林悦',
    text:task.incoming,source:'peer',mentionedMe:true,createTimeMs:task.updatedAtMs}];
  const actions=[];
  function reply({method,params}) {
    if (method==='snapshot') return state;
    if (method==='data.messages' && params.chatId===task.chatId) return {messages,total:messages.length};
    if (method==='approvals.decide') {
      assert.deepEqual(params,{approvalId:'assist-approval',decision:'approve'});
      state.agent.approvals=[];
      Object.assign(task,{ownerReview:'handling',humanReplied:true,pendingCalls:[]});
      messages.unshift({messageId:'om_echo',chatId:task.chatId,msgType:'text',text,source:'agent_echo',createTimeMs:task.updatedAtMs+1000});
      state.data.messageCount++;
    } else if (method==='tasks.inbox') {
      assert.deepEqual(params,{taskId:'human-item',version:task.informationVersion,action:params.action,note:params.action==='answer'?note:''});
      if (params.action==='takeover') task.ownerReview='handling';
      else if (params.action==='answer') {
        delete task.ownerReview;
        state.agent.approvals=[{...approval,approvalId:'assist-approval',taskId:task.taskId,incoming:task.incoming,
          reason:'请核对并确认这条回复。',informationVersion:task.informationVersion+1,expiresAtMs:Date.now()+60000,
          arguments:{chatId:task.chatId,text,parentMessageId:'om_onsite',sourceDocumentIds:[]}}];
      } else {
        assert.equal(params.action,'handled');
        task.status='completed';
      }
    } else return;
    actions.push(params.action ?? params.decision);
    task.informationVersion++;
    return state;
  }
  async function check(nav) {
    const viewport=page.viewportSize();
    const inbox=page.locator('.vo .inbox'), dialog=page.getByRole('dialog');
    const card=page.locator('.vc-thread .dock');
    const button=name=>card.getByRole('button',{name,exact:true});
    const capture=async name=>{
      await page.locator('.vc-content>.vs-notice-banner button').evaluateAll(buttons=>buttons.forEach(b=>b.click()));
      await page.mouse.move(0,0);
      await page.screenshot({path:join(work,name+'.png'),animations:'disabled'});
      assert.deepEqual(await card.evaluate(el=>[el,...el.querySelectorAll('.draft,.human-review .editor-title,.draft-actions')]
        .filter(n=>n.scrollWidth>n.clientWidth+1).map(n=>[n.className,n.scrollWidth,n.clientWidth])),[]);
    };
    await page.evaluate(s=>globalThis.pushState(s),state);
    await inbox.locator('.proposal p').filter({hasText:humanHandling.summary}).waitFor();
    await inbox.getByRole('button',{name:'查看详情',exact:true}).click();
    await dialog.getByText(humanHandling.reason).waitFor();
    assert.equal(await dialog.locator('textarea,.directions').count(),0);
    await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await dialog.waitFor({state:'hidden'});
    await page.setViewportSize({width:960,height:700});
    await nav('会话');
    await card.getByText('需要你亲自处理',{exact:true}).waitFor();
    assert.equal(await page.locator('.detail-title .identity small').innerText(),'本轮不会自动发送');
    await capture('human-handling');
    await button('转为任务').click();
    assert.equal(await card.getByRole('textbox',{name:'任务名称'}).inputValue(),humanHandling.summary);
    await button('取消').click();
    assert.deepEqual(actions,[]);
    await button('我来处理').click();
    await card.getByText('你已接手，事项仍待处理',{exact:true}).waitFor();
    await button('补充要点').click();
    await card.getByRole('textbox',{name:'补充信息'}).fill(note);
    await button('辅助起草').click();
    await card.getByText('确认发送后，这件事仍会保留在「待处理」。',{exact:true}).waitFor();
    assert.deepEqual(actions,['takeover','answer']);
    assert.equal(await card.getByRole('textbox',{name:'回复草稿'}).inputValue(),text);
    await capture('human-assistance');
    await button('确认发送').click();
    await card.getByText('已回复，事项仍待处理',{exact:true}).waitFor();
    await page.locator('.history .msg.mine').getByText(text,{exact:true}).waitFor();
    assert.equal(await button('辅助起草').count(),0);
    await capture('human-replied');
    await button('我已处理').press('Enter');
    await card.locator('.human-reason').waitFor({state:'detached'});
    assert.deepEqual(actions,['takeover','answer','approve','handled']);
    await page.setViewportSize(viewport);
    await nav('概览');
  }
  return {reply,check};
}
