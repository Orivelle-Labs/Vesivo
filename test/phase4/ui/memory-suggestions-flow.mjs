import assert from 'node:assert/strict';
import { join } from 'node:path';

// The archived service has no confirmed-memory organizer. Use fixed native
// receipts here. Rust covers the model request, storage, revalidation and undo.
export function memorySuggestionsFixture(page,work,accountKey,now) {
  const original=[
    ['preference','回复先给结论，再用一两句话说明原因。'],
    ['preference','把结论放在回复开头，理由用一两句话带过。'],
    ['preference','开会前一天，把议题发到群里。'],
    ['preference','会前在议题里标出需要大家一起决定的事项。'],
    ['knowledge','设计评审安排在每周三 15:00。'],
    ['knowledge','每周四 15:00 开设计评审会。'],
  ].map(([category,text],i)=>({
    memoryId:'confirmed-'+i,accountKey,category,text,trust:'owner',kind:category==='knowledge'?'fact':'owner_preference',
    chatId:'oc_group',scope:'chat',allowedChatIds:['oc_group'],source:{type:'scheduled',messageIds:['om_confirmed_'+i]},
    createdAtMs:now-i*86400000,updatedAtMs:now-i*86400000,expiresAtMs:null,
  }));
  const pending=[{...original[0],pending:true,memoryId:'pending-only',text:'这条仍然需要本人确认。'}];
  const suggestions=[
    {groupId:'a'.repeat(64),kind:'duplicate',title:'回复先给结论',memoryIds:['confirmed-0','confirmed-1'],
      suggestedText:'开头直接给出结论，接着用一两句话说明理由。'},
    {groupId:'b'.repeat(64),kind:'complement',title:'开会前一天',memoryIds:['confirmed-2','confirmed-3'],
      suggestedText:'开会前一天把议题发到群里，并标明需要大家共同决定的事项。'},
    {groupId:'c'.repeat(64),kind:'conflict',title:'设计评审时间',memoryIds:['confirmed-4','confirmed-5']},
  ];
  const text='先给出明确结论，再用一两句话解释原因。';
  const origins=original.slice(0,2).map(({source,chatId})=>({...source,chatId}));
  const merged=[{...original[0],text,source:{type:'merged',origins,messageIds:origins.flatMap(o=>o.messageIds)}},...original.slice(2)];
  const chosen=merged.map(row=>row.memoryId==='confirmed-4'?{...row,disabled:true}:row);
  const choose={groupId:suggestions[2].groupId,action:'choose',memoryId:'confirmed-5'};
  const receipts=[
    [{groupId:suggestions[0].groupId,action:'merge',text},merged,suggestions.slice(1)],
    [{groupId:suggestions[1].groupId,action:'keep'},merged,suggestions.slice(2)],
    [choose,chosen,[]],
    [{action:'undo',changeId:'change-3'},merged,suggestions.slice(2)],
    [choose,chosen,[]],
  ];
  let step=0,rows=original,groups=[];
  const version=()=>rows===original?'original':rows===merged?'merged':'chosen';
  function project(snapshot) {
    // Intentionally put the second member of every pair beyond the preview.
    Object.assign(snapshot.data,{memoryCount:rows.length,proposalCount:pending.length,
      memoryVersion:version(),proposalVersion:'pending-only'});
    Object.assign(snapshot.agent,{memories:rows.slice(0,1),memorySuggestions:groups});
  }
  function list({offset,limit,section}) {
    const items=section==='proposals'?pending:rows;
    return {memories:items.slice(offset,offset+limit),total:items.length,version:section?'pending-only':version()};
  }
  function organize() {
    groups=suggestions;
    return groups.length;
  }
  function resolve(params) {
    const [expected,next,remaining]=receipts[step];
    assert.deepEqual(params,expected);
    rows=next;groups=remaining;step++;
    return params.action==='undo'?{}:{changeId:'change-'+step};
  }
  const panel=page.getByRole('dialog',{name:'记忆整理建议',exact:true});
  const queue=panel.getByRole('region',{name:'整理建议列表'});
  const item=index=>queue.getByRole('button',{name:suggestions[index].title,exact:true});
  const originals=panel.getByRole('group',{name:'两条已确认的记忆',exact:true});
  const button=name=>panel.getByRole('button',{name,exact:true});
  const shot=async name=>{
    await page.screenshot({path:join(work,'memory-'+name+'.png'),animations:'disabled'});
    assert.ok(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  };
  async function fromConfig(config) {
    await config.getByRole('button',{name:'查看建议'}).click();
    await originals.getByText(original[1].text,{exact:true}).waitFor();
    await panel.locator(':focus').waitFor();
    await panel.getByText(suggestions[0].suggestedText,{exact:true}).waitFor();
    assert.equal(await item(0).getAttribute('aria-current'),'true');
    await button('暂时跳过本组').click();
    await originals.getByText(original[3].text,{exact:true}).waitFor();
    await panel.getByText(suggestions[1].suggestedText,{exact:true}).waitFor();
    assert.equal(await item(1).getAttribute('aria-current'),'true');
    assert.equal(await queue.getByRole('button').count(),3);
    await button('关闭整理建议').click();
    await config.getByRole('button',{name:'整理一次'}).waitFor();
    assert.equal(step,0,'skip and close must not resolve a group');
  }
  async function fromPage() {
    const signal=page.getByRole('region',{name:'已确认记忆的整理提示'});
    await signal.getByText('3 组已确认记忆可整理').waitFor();
    assert.match(await signal.innerText(),/1 组重复.*1 组互补.*1 组冲突/);
    const waiting=page.getByRole('button',{name:'个人偏好待确认 1',exact:true});
    await waiting.waitFor();
    const saved=page.locator('.memory .memrow');
    assert.equal(await saved.count(),6);
    await page.screenshot({path:join(work,'memory-suggestions.png'),animations:'disabled'});
    const search=page.getByRole('searchbox',{name:'搜索记忆'});
    await search.fill('设计评审');
    await signal.getByRole('button',{name:'查看建议'}).click();
    await item(0).click();
    // The search hides these originals on the memory page, not in the group.
    for(const row of original.slice(0,2))await originals.getByText(row.text,{exact:true}).waitFor();
    await shot('duplicate');
    await button('编辑合并后的内容').click();
    const editor=panel.getByRole('textbox',{name:'合并后的内容'});
    assert.equal(await editor.inputValue(),suggestions[0].suggestedText);
    await editor.fill('  ');
    assert.ok(await button('确认合并').isDisabled());
    await button('还原建议').click();
    await button('编辑合并后的内容').click();
    assert.equal(await editor.inputValue(),suggestions[0].suggestedText);
    await editor.fill(text);
    await button('确认合并').click();
    await item(0).waitFor({state:'hidden'});
    await item(1).click();
    await originals.getByText(original[3].text,{exact:true}).waitFor();
    await shot('complement');
    await button('两条都保留').click();
    await item(1).waitFor({state:'hidden'});
    await item(2).click();
    const radios=panel.getByRole('radio');
    await radios.nth(1).waitFor();
    assert.equal(await radios.count(),2);
    assert.deepEqual(await panel.getByRole('radiogroup').locator('mark').allInnerTexts(),['周三','周四']);
    assert.ok(!await radios.first().isChecked()&&!await radios.last().isChecked());
    assert.ok(await button('确认保留').isDisabled());
    assert.equal(await button('确认合并').count(),0);
    await radios.last().check();
    await shot('conflict');
    await button('确认保留').click();
    const done=panel.getByText('整理建议已全部处理',{exact:true});
    await done.waitFor();
    await button('撤销').click();
    await radios.last().waitFor();
    assert.equal(await button('撤销').count(),0,'only the most recent decision may be undone');
    await radios.last().check();
    await button('确认保留').click();
    await done.waitFor();
    assert.equal(step,receipts.length);
    await panel.getByText('已合并 1 组 · 保留原样 1 组 · 已解决冲突 1 组').waitFor();
    await shot('organized');
    await button('返回记忆').click();
    await panel.waitFor({state:'hidden'});
    await signal.waitFor({state:'hidden'});
    await waiting.waitFor();
    await search.clear();
    await saved.getByText(text,{exact:true}).waitFor();
    assert.equal(await saved.count(),5);
    await saved.getByText(text,{exact:true}).click();
    const detail=page.getByRole('dialog',{name:'记忆详情',exact:true});
    await detail.locator(':focus').waitFor();
    await detail.getByRole('button',{name:'查看合并来源'}).click();
    await detail.getByText(/^2\. .* · 回复学习$/).waitFor();
    await detail.getByRole('button',{name:'关闭',exact:true}).click();
    await detail.waitFor({state:'hidden'});
    for(const row of original.slice(2))assert.equal(await saved.getByText(row.text,{exact:true}).count(),1);
    assert.match(await saved.filter({hasText:original[4].text}).innerText(),/已禁用/);
    assert.doesNotMatch(await saved.filter({hasText:original[5].text}).innerText(),/已禁用/);
  }
  return {project,list,organize,resolve,fromConfig,fromPage};
}
