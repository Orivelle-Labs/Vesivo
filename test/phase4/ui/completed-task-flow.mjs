// Reuse the two pages of local work and completed delegations in tasks-browser-flow.
import assert from 'node:assert/strict';

export async function completedTaskFlow({page,state,work,mutations,push,el,button,click,tab,shot,dialog,search,rejectNextDelete}) {
  const checkbox=name=>page.getByRole('checkbox',{name,exact:true});
  const menuItem=name=>page.getByRole('menuitem',{name,exact:true});
  const manage=async()=>{await click('管理',el('.vt .tabbar'));await menuItem('批量选择').waitFor();};
  const cancel=async()=>{await click('取消',dialog);await dialog.waitFor({state:'hidden'});};
  const view=title=>button('查看 '+title);
  const readMotion=()=>el('.vt .board').evaluate(async board=>{
    await new Promise(requestAnimationFrame);
    await Promise.allSettled(board.getAnimations({subtree:true}).map(a=>a.finished));
    return globalThis.deleteMotion;
  });
  assert.equal(await button('删除任务').count(),0);
  // A retention sweep drops obsolete details, while the owner stays on 已完成.
  const initialWrites=mutations.length;
  const probe={...work.find(t=>t.taskId==='done0'),taskId:'probe',title:'删除回归'};
  work.push(probe);state.agent.workVersion++;await push();
  await tab('done');
  await view(probe.title).click();
  const submitProbe=async reason=>{
    rejectNextDelete(reason);
    await click('删除任务');
    await dialog.getByText(probe.title,{exact:true}).waitFor();
    await click('确认删除',dialog);
  };
  // Protect both a version change and a changed row on a reloaded page,
  // even if a stale worker reported an unchanged list version.
  for(const reason of ['changed','edited']) {
    const previous=mutations.length;
    await submitProbe(reason);
    await dialog.getByRole('alert').filter({hasText:'已完成任务已变化，请重新核对后再删除。'}).waitFor();
    assert.ok(await button('确认删除',dialog).isDisabled());
    await cancel();
    assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true');
    assert.equal(mutations.length,previous+1);
    await view(probe.title).click();
  }
  await submitProbe('expired');
  await dialog.waitFor({state:'hidden'});
  await view(probe.title).waitFor({state:'detached'});
  assert.equal(mutations.length,initialWrites+4,'only unrelated expiry may be retried once');
  assert.deepEqual(mutations.at(-1),mutations.at(-2));
  assert.deepEqual(mutations.at(-1).taskIds,['probe']);
  assert.equal(await el('[data-tab="done"]').getAttribute('aria-pressed'),'true','body expiry must not navigate');
  assert.equal(await el('.vs-error-banner').count(),0);
  const before=mutations.length;
  const checkWrite=(offset,ids)=>{
    assert.equal(mutations.length,before+offset);
    const {method,taskIds,workVersion}=mutations.at(-1);
    assert.equal(method,'tasks.deleteCompleted');
    assert.deepEqual(new Set(taskIds),new Set(ids));
    assert.equal(workVersion,state.agent.workVersion-1);
  };
  await search.fill('已完成样例');
  await view('已完成样例 0').click();
  await el('.vt .board').evaluate(board=>{
    globalThis.deleteMotion=[];
    board.addEventListener('animationstart',e=>{
      if (e.animationName==='vt-task-out') globalThis.deleteMotion.push(['out',e.target.querySelector('strong')?.textContent,e.target.inert]);
      if (e.animationName==='vt-task-in') globalThis.deleteMotion.push(['in',e.target.querySelector('h2')?.textContent]);
    });
    board.addEventListener('transitionrun',e=>{
      if (e.propertyName==='transform' && e.target.classList.contains('vt-task-move'))
        globalThis.deleteMotion.push(['move',e.target.querySelector('strong')?.textContent]);
    });
  });
  await click('删除任务');
  await dialog.getByText('已完成样例 0',{exact:true}).waitFor();
  await shot('delete-single');
  await cancel();
  assert.equal(mutations.length,before);
  rejectNextDelete();
  await click('删除任务');
  await click('确认删除',dialog);
  await dialog.getByRole('alert').filter({hasText:'已完成任务已变化，请重新核对后再删除。'}).waitFor();
  await cancel();
  assert.equal(mutations.length,before+1,'a rejected delete is never automatically retried');
  assert.ok(await view('已完成样例 0').isVisible());
  assert.equal(await page.evaluate(()=>globalThis.deleteMotion.length),0,'cancel and conflict must not animate a deletion');
  await click('删除任务');
  await button('确认删除',dialog).evaluate(b=>{b.click();b.click();});
  await dialog.waitFor({state:'hidden'});
  await view('已完成样例 0').waitFor({state:'detached'});
  await el('.vt .hero h2').getByText('已完成样例 1',{exact:true}).waitFor();
  const motion=await readMotion();
  assert.deepEqual(motion.filter(([kind])=>kind==='out'),[['out','已完成样例 0',true]],
    'the matching event and reply animate one non-interactive outgoing row');
  assert.deepEqual(motion.filter(([kind])=>kind==='in'),[['in','已完成样例 1']]);
  assert.ok(motion.some(([kind,title])=>kind==='move' && title==='已完成样例 1'));
  assert.equal(await search.inputValue(),'已完成样例');
  checkWrite(2,['done0']);

  // A search may select all matching rows, never the rest of the account.
  await page.emulateMedia({reducedMotion:'reduce'});
  await page.evaluate(()=>{globalThis.deleteMotion=[];});
  await search.fill('跨页检索');
  await manage();
  assert.equal(await menuItem('清空已完成').count(),0);
  await menuItem('批量选择').click();
  await checkbox('选择 跨页检索回归').click();
  await search.fill('已完成样例 9');
  assert.ok(await button('删除所选').isDisabled(),'a new search drops previous selections');
  const hits=work.filter(t=>t.title.startsWith('已完成样例 9'));
  assert.ok(hits.some(t=>work.indexOf(t)<100) && hits.some(t=>work.indexOf(t)>=100));
  await checkbox('全选结果').click();
  await click('取消选择 已完成样例 90');
  const selected=hits.filter(t=>t.taskId!=='done90').map(t=>t.taskId);
  const submit='删除 '+selected.length+' 项';
  assert.equal(await checkbox('全选结果').getAttribute('aria-checked'),'mixed');
  await shot('delete-selected');
  await click('删除所选');
  await button(submit,dialog).waitFor();
  await cancel();
  assert.equal(mutations.length,before+2);
  assert.equal(await checkbox('选择 已完成样例 90').isChecked(),false);
  assert.ok(await checkbox('选择 已完成样例 97').isChecked());
  await page.setViewportSize({width:390,height:844});
  await shot('delete-selected-narrow');
  await click('删除所选');
  await button(submit,dialog).waitFor();
  await shot('delete-confirm-narrow');
  await click(submit,dialog);
  await view('已完成样例 90').waitFor();
  assert.equal(await el('.vt .feed .task').count(),1);
  assert.deepEqual(await readMotion(),[],'reduced motion skips exits, shifts and detail animation');
  checkWrite(3,selected);
  assert.ok(work.some(t=>t.taskId==='tail'));
  await page.setViewportSize({width:1248,height:868});
  await page.emulateMedia({reducedMotion:'no-preference'});
  await search.fill('');

  const delegated=work.find(t=>t.delegation?.stage==='completed' && t.result?.evidence?.confirmedBy!=='owner_archive');
  await view(delegated.title).click();
  await click('删除任务',el('.delegation'));
  await dialog.getByText(delegated.title,{exact:true}).waitFor();
  await cancel();
  const completed=()=>work.filter(t=>t.status==='completed' && !t.bodyDeleted);
  await manage();
  await shot('delete-manage');
  await menuItem('清空已完成').click();
  const original=button('清空 '+completed().length+' 项',dialog);
  await original.waitFor();
  // Another action has reopened one task since the owner saw the count.
  work.find(t=>t.taskId==='tail').status='waiting_information';
  state.agent.workVersion++;await push();
  await dialog.getByRole('alert').waitFor();
  assert.ok(await original.isDisabled());
  await cancel();
  assert.equal(mutations.length,before+3);
  const ids=completed().map(t=>t.taskId);
  const kept=structuredClone(work.filter(t=>!ids.includes(t.taskId)));
  await manage();
  await menuItem('清空已完成').click();
  await button('清空 '+ids.length+' 项',dialog).waitFor();
  await shot('delete-clear');
  await page.evaluate(()=>{globalThis.deleteMotion=[];});
  await click('清空 '+ids.length+' 项',dialog);
  await el('.feed').getByText('还没有已完成的任务',{exact:true}).waitFor();
  const cleared=await readMotion();
  const visibleExits=cleared.filter(([kind,title])=>kind==='out' && title);
  assert.ok(visibleExits.length>0 && visibleExits.length<ids.length,'only previously visible rows leave');
  assert.ok(visibleExits.every(([, ,inert])=>inert));
  assert.equal(cleared.filter(([kind])=>kind==='in').length,2,'both empty panes enter exactly once');
  checkWrite(4,ids);
  assert.deepEqual(work,kept,'clear preserves reopened, pending and unrelated work');
  assert.equal(await button('删除任务').count(),0);
}
