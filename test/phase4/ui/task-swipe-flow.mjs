import assert from 'node:assert/strict';

// Exercise both pages of tasks.work. The visible order differs from the
// snapshot order so the selected neighbour must come from the rendered list.
export async function taskSwipeFlow({page,state,task,work,at,mutations,push,el,click,tab,heading,dialog,undoLast,search,holdLocal}) {
  await page.setViewportSize({width:1248,height:868});
  await page.emulateMedia({reducedMotion:'reduce'});
  await search.fill('');
  const todo=Array.from({length:55},(_,i)=>task('todo'+i,'跟进安排 '+i,0,'',at(9,i)));
  const done=Array.from({length:62},(_,i)=>task('done'+i,'完成记录 '+i,1,'',null,{status:'completed',updatedAtMs:at(14,-i)}));
  work.splice(0,work.length,...done,...todo.reverse(),
    task('review','待确认进展',2,'',null,{participation:'progress'}),
    task('unknown','待核对结果',3,'',null,{status:'unknown'}));
  state.agent.workVersion++;
  await push();
  const feed=el('.vt .feed'), row=id=>el('.task[data-swipe-key="'+id+'"]');
  const position=()=>feed.evaluate(list=>[list.scrollTop,list.querySelector('[aria-current=true]')?.getBoundingClientRect().top]);
  const select=async id=>{
    await row(id).evaluate(r=>r.scrollIntoView({block:'center'}));
    await row(id).locator('.hit').click();
    return position();
  };
  async function expose(id,label) {
    const target=row(id), action=target.locator('[data-swipe-action]');
    const before=mutations.length;
    const {x,y,width,height}=await target.boundingBox();
    await page.mouse.move(x+width*.8,y+height/2);
    await page.mouse.down();
    await page.mouse.move(x+width*.7,y+height*.6);
    await page.mouse.move(x+width*.1,y+height*1.6,{steps:5});
    await page.mouse.up();
    await action.waitFor();
    assert.equal(await action.innerText(),label);
    assert.equal(await el('[data-swipe-state=open]').count(),1);
    assert.equal(mutations.length,before,'even a long cross-row drag only reveals the action');
    await action.click();
    await dialog.waitFor();
    assert.equal(mutations.length,before,'confirmation required');
  }

  await tab('confirm');
  await el('.feed .task').first().waitFor();
  assert.equal(await el('.task[data-swipe-key]').count(),0);
  await tab('todo');
  const before=await select('todo43');
  assert.ok(before[0]>2000);
  const handle=row('todo43').locator('.hit');
  assert.equal(await handle.getAttribute('aria-keyshortcuts'),'ArrowLeft');
  await handle.press('ArrowLeft');
  assert.ok(await row('todo43').locator('[data-swipe-action]').evaluate(b=>b===document.activeElement));
  await page.keyboard.press('Escape');
  assert.ok(await handle.evaluate(b=>b===document.activeElement));
  await expose('todo43','移出');
  await click('返回',dialog);
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(await position(),before);
  await expose('todo43','移出');
  await click('移出待办',dialog);
  await heading('跟进安排 44');
  assert.equal(mutations.at(-1).action,'remove');
  assert.deepEqual(await position(),before);
  await undoLast();
  await heading('跟进安排 43');
  assert.deepEqual(await position(),before);
  await row('todo43').locator('button.mark').click();
  await heading('跟进安排 44');
  assert.deepEqual(await position(),before);
  await undoLast();
  await heading('跟进安排 43');

  // A deliberate move during either request wins. Keep the visible row
  // anchored even when undo inserts the earlier task above the viewport.
  const release=holdLocal('complete');
  try {
    await row('todo43').locator('button.mark').click();
    await select('todo12');
  } finally { release(); }
  await undoLast();
  await heading('跟进安排 12');
  await row('todo12').locator('button.mark').click();
  await heading('跟进安排 13');
  const finishUndo=holdLocal('undo');
  let selectedY;
  try {
    await click('撤销');
    await click('查看 跟进安排 44');
    await heading('跟进安排 44');
    selectedY=(await position())[1];
  } finally { finishUndo(); }
  await el('.snack').getByText('已撤销',{exact:true}).waitFor();
  await heading('跟进安排 44');
  assert.equal((await position())[1],selectedY);
  await expose('todo44','移出');
  await click('移出待办',dialog);
  await heading('跟进安排 45');
  await row('todo20').evaluate(r=>r.scrollIntoView({block:'center'}));
  const moved=await position();
  await undoLast();
  await heading('跟进安排 45');
  assert.equal((await position())[0],moved[0]);

  await select('todo43');
  await row('todo43').locator('button.mark').click();
  await heading('跟进安排 44');
  await tab('done');
  await search.fill('完成记录');
  const prior=await select('done46');
  await undoLast();
  await heading('完成记录 46');
  assert.equal(await search.inputValue(),'完成记录');
  assert.deepEqual(await position(),prior);
  await expose('done47','删除');
  await dialog.getByText('完成记录 47',{exact:true}).waitFor();
  await click('确认删除',dialog);
  await dialog.waitFor({state:'hidden'});
  await row('done46').waitFor();
  assert.equal(await row('done47').count(),0);
  await heading('完成记录 46');
  assert.deepEqual(mutations.at(-1).taskIds,['done47']);
  assert.deepEqual(await position(),prior);
  await select('done61');
  await expose('done61','删除');
  await click('确认删除',dialog);
  await heading('完成记录 60');
  assert.equal(await search.inputValue(),'完成记录');
  assert.ok((await position())[0]>3000);
}
