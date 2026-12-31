import assert from 'node:assert/strict';
import {localDay} from '../../../client/tasks.ts';

// The worker owns recognition. Exercise the same task list as a follow-up
// moves from an observed group reply to the owner's decision.
export async function participationFlow({page,state,task,getWork,at,mutations,push,el,button,click,tab,shot,heading,dialog,undoLast,search}) {
  const start=mutations.length;
  const make=(id,title,chat,instruction,participation,context,dueAtMs=null)=>{
    const t=task(id,title,chat,instruction,dueAtMs,{participation,contextMessageIds:['question-'+id]});
    t.sourceMessages=[
      {chatId:t.chatId,messageId:'question-'+id,source:'peer',senderName:'林悦',text:context,createTimeMs:at(10,23)},
      {chatId:t.chatId,messageId:t.source.messageIds[0],source:'self_unattributed',text:instruction,createTimeMs:at(10,25)},
    ];
    return t;
  };
  const check=make('candidate','核对接口变更范围',0,'这个我再考虑一下吧','confirm','接口改动范围要不要再核对一下？');
  const action=make('scope','查看提测清单',4,'那我下周一看看吧','action','提测清单还要请你过一遍。');
  action.dueDay=localDay(at(10,25),7-(new Date(at(10,25)).getDay()+6)%7);
  const wait=make('test','复测导出功能',2,'等修复了我再复测。','waiting','导出文件为空，今天会修复。',at(14,0,1));
  const watch=make('decision','查看灰度方案结论',0,'你们先讨论，有结论告诉我。','watch','灰度范围还有分歧，下午再定。');
  const footer=el('.vt .foot');
  const aligned=async name=>{
    // Wait for Chromium to composite the resized native shell before checking
    // hit targets and capturing a narrow viewport.
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))));
    const line=await footer.locator('button').evaluateAll(buttons=>buttons.map(b=>{
      const r=b.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;
      return b.contains(document.elementFromPoint(x,y)) ? y : NaN;
    }));
    assert.ok(line.length && Math.max(...line)-Math.min(...line)<2,name+' keeps the actions aligned');
  };
  const capture=async name=>{
    await el('.vt .snack button[aria-label="关闭提示"]').evaluateAll(items=>items.forEach(b=>b.click()));
    await aligned(name);
    await shot('participation-'+name);
  };
  const pill=label=>el('.vt .pill').getByText(label,{exact:true}).waitFor();
  const read=title=>click('查看 '+title);
  const update=async()=>{state.agent.workVersion++;await push();};
  const find=id=>getWork().find(t=>t.taskId===id);
  const expectCount=async (todo,confirm)=>{
    for (const [key,n] of [['todo',todo],['confirm',confirm]])
      await el('[data-tab="'+key+'"] b').getByText(String(n),{exact:true}).waitFor();
    const nav=el('.vs-nav-item.is-active');
    assert.equal(await nav.locator('.vs-nav-count').innerText(),String(todo+confirm));
    assert.equal(await nav.getAttribute('title'),confirm ? confirm+' 条群聊事项待确认' : null);
    assert.equal(await nav.locator('.has-review').count(),confirm ? 1 : 0);
    if (confirm) {
      assert.equal(await nav.getAttribute('aria-label'),`任务 ${todo+confirm}，${confirm} 条群聊事项待确认`);
      assert.equal(await nav.locator('.has-review').evaluate(b=>getComputedStyle(b,'::before').width),'6px');
    }
  };
  state.agent.delegationSuggestions=[];
  state.agent.overview.upcoming=[check,action,wait];
  getWork().push(action,check,watch,wait);
  await update();
  await tab('todo');
  await expectCount(3,1);
  await read(action.title);
  await page.getByText(action.instruction,{exact:true}).waitFor();
  await pill('待我处理');
  await capture('action');
  await el('.vt .group').filter({hasText:'等待进展'}).waitFor();
  await read(watch.title);
  await pill('等待结论');
  await read(wait.title);
  await pill('等待进展');
  await capture('waiting');
  await page.setViewportSize({width:320,height:720});
  await capture('waiting-small');
  await click('暂停跟进',footer);
  await button('恢复跟进',footer).waitFor();
  await capture('paused-small');
  await click('恢复跟进',footer);
  await pill('等待进展');
  await page.setViewportSize({width:1248,height:868});
  await el('.vs-nav-item[href="#/overview"]').click();
  const overview=el('.vo .jobinfo').filter({hasText:check.title});
  await overview.getByText('待确认',{exact:true}).waitFor();
  assert.equal(await button('完成'+check.title).count(),0);
  await overview.click();
  await heading(check.title);
  await pill('可能需要我跟进');
  await page.getByText(check.instruction,{exact:true}).waitFor();
  assert.equal(await button('标记完成',footer).count(),0);
  assert.equal(await button('交给青雀',footer).count(),0);
  await capture('candidate');
  await click('忽略',footer);
  await expectCount(3,0);
  assert.equal(find(check.taskId).status,'cancelled');
  await undoLast();
  await heading(check.title);
  await click('加入待办',footer);
  await expectCount(4,0);
  assert.deepEqual(mutations.at(-1),{method:'tasks.local',action:'accept',taskId:check.taskId,version:check.localVersion});
  await pill('待我处理');
  await undoLast();
  await heading(check.title);
  await click('编辑',footer);
  await dialog.locator('#task-title').fill('核对导出接口变更范围');
  await click('加入待办',dialog);
  await heading('核对导出接口变更范围');
  await pill('我来跟进');
  await expectCount(4,0);
  await read(wait.title);
  const current=find(wait.taskId);
  const text='已经修复导出功能，测试环境可以复测了。';
  const version='b'.repeat(64);
  Object.assign(current,{beforeProgress:current.participation,participation:'progress',lastProgress:text,localVersion:version,updatedAtMs:at(13)});
  current.contextMessageIds.push('fix');
  current.sourceMessages.push({chatId:current.chatId,messageId:'fix',source:'peer',senderName:'陈清',text,createTimeMs:at(13)});
  await update();
  await expectCount(3,1);
  await pill('有新进展');
  await page.getByText('最新进展',{exact:true}).waitFor();
  await page.getByText(wait.instruction,{exact:true}).waitFor();
  assert.equal(await page.getByText(text,{exact:true}).count(),1);
  await capture('progress');
  await click(state.chats.find(c=>c.chatId===wait.chatId).name);
  await dialog.getByText(text,{exact:true}).waitFor();
  await click('关闭',dialog);
  await search.fill('可以复测');
  await expectCountFiltered();
  await search.fill('');
  await read(wait.title);
  await page.setViewportSize({width:390,height:844});
  state.preferences.appearance='dark';
  await push();
  await el('html[data-vs-theme="dark"]').waitFor();
  await capture('progress-narrow');
  await page.setViewportSize({width:320,height:720});
  await capture('progress-small');
  const cue=el('.vs-nav-item.is-active .has-review');
  assert.ok(await cue.isVisible());
  assert.ok(await cue.evaluate(b=>{
    const dot=getComputedStyle(b,'::before');
    return b.getBoundingClientRect().left + parseFloat(dot.left) + parseFloat(dot.width)
      <= b.closest('a').getBoundingClientRect().right;
  }));
  assert.equal(await button('忽略',footer).count(),0);
  await click('忽略进展',footer);
  await pill('等待进展');
  assert.equal(await cue.count(),0);
  assert.deepEqual(mutations.at(-1),{method:'tasks.local',action:'dismissProgress',taskId:wait.taskId,version});
  assert.equal(find(wait.taskId).status,'waiting_information');
  assert.equal(find(wait.taskId).dueAtMs,wait.dueAtMs);
  assert.equal(getWork().length,4);
  await page.getByText(wait.instruction,{exact:true}).waitFor();
  assert.equal(await page.getByText(text,{exact:true}).count(),0);
  await aligned('dismissed-small');
  await shot('participation-dismissed-small');
  await page.setViewportSize({width:1248,height:868});
  await expectCount(4,0);
  await aligned('dismissed');
  await shot('participation-dismissed');
  await undoLast();
  await expectCount(3,1);
  await pill('有新进展');
  await page.getByText(text,{exact:true}).waitFor();
  await read(wait.title);
  await page.setViewportSize({width:390,height:844});
  await click('加入待办',footer);
  await pill('待我处理');
  assert.deepEqual(mutations.at(-1),{method:'tasks.local',action:'accept',taskId:wait.taskId,version});
  await page.setViewportSize({width:320,height:720});
  assert.equal(await button('交给青雀',footer).count(),1);
  await aligned('accepted-small');
  await page.setViewportSize({width:390,height:844});
  await undoLast();
  await pill('有新进展');
  await click('标记完成',footer);
  await expectCount(3,0);
  assert.equal(find(wait.taskId).status,'completed');
  assert.equal(getWork().length,4);
  assert.deepEqual(mutations.slice(start).map(m=>m.method==='tasks.local' && m.action),
    ['pause','resume','remove','undo','accept','undo','edit','dismissProgress','undo','accept','undo','complete']);

  async function expectCountFiltered() {
    await el('[data-tab="todo"] b').getByText('0',{exact:true}).waitFor();
    assert.equal(await el('.vt .task').count(),1);
    assert.equal(await el('.vs-nav-item.is-active .vs-nav-count').innerText(),'4');
  }
}
