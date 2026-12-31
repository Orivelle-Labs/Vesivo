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
    ['knowledge','设计评审安排在每周三 15:00。','verified','global'],
    ['knowledge','每周四 15:00 开设计评审会。','verified','global'],
    // A learning update is bound to the original chat and its evidence.
    ['knowledge','报销前需检查发票是否已被草稿占用。','pending'],
    ['knowledge','报销前需检查发票是否已被草稿占用。'],
  ].map(([category,text,verification='verified',scope='chat'],i,all)=>({
    memoryId:'confirmed-'+i,accountKey,category,text,trust:'owner',kind:category==='knowledge'?'fact':'owner_preference',
    chatId:'oc_group',scope,allowedChatIds:['oc_group'],source:{type:'scheduled',messageIds:['om_confirmed_'+i]},
    ...(category==='knowledge'?{knowledgeType:'rule',verification}:{}),
    ...(scope==='global'?{globalKnowledgeApproved:true}:{}),
    createdAtMs:now-(all.length-i)*86400000,updatedAtMs:now-(all.length-i)*86400000,expiresAtMs:null,
  }));
  const pending=[{...original[0],pending:true,memoryId:'pending-only',text:'这条仍然需要本人确认。'}];
  const suggestions=[
    {groupId:'a'.repeat(64),kind:'duplicate',title:'回复先给结论',memoryIds:['confirmed-0','confirmed-1'],
      suggestedText:'开头直接给出结论，接着用一两句话说明理由。'},
    {groupId:'b'.repeat(64),kind:'complement',title:'开会前一天',memoryIds:['confirmed-2','confirmed-3'],
      suggestedText:'开会前一天把议题发到群里，并标明需要大家共同决定的事项。'},
    {groupId:'c'.repeat(64),kind:'conflict',title:'设计评审时间',memoryIds:['confirmed-4','confirmed-5']},
    {groupId:'d'.repeat(64),kind:'conflict',evidenceOnly:true,title:'核对新增依据',memoryIds:['confirmed-6','confirmed-7']},
  ];
  const text='先给出明确结论，再用一两句话解释原因。';
  const origins=original.slice(0,2).map(({source,chatId})=>({...source,chatId}));
  const merged=[{...original[0],text,source:{type:'merged',origins,messageIds:origins.flatMap(o=>o.messageIds)}},...original.slice(2)];
  const updated=merged.map(row=>row.memoryId==='confirmed-6'?{...row,disabled:true}:row);
  const chosen=updated.map(row=>row.memoryId==='confirmed-4'?{...row,disabled:true}:row);
  const choose={groupId:suggestions[2].groupId,action:'choose',memoryId:'confirmed-5'};
  const receipts=[
    [{groupId:suggestions[0].groupId,action:'merge',text},merged,suggestions.slice(1)],
    [{groupId:suggestions[1].groupId,action:'keep'},merged,suggestions.slice(2)],
    [{groupId:suggestions[3].groupId,action:'choose',memoryId:'confirmed-7'},updated,[suggestions[2]]],
    [choose,chosen,[]],
    [{action:'undo',changeId:'change-4'},updated,[suggestions[2]]],
    [choose,chosen,[]],
  ];
  let step=0,rows=original,groups=[];
  const version=()=>rows===original?'original':rows===merged?'merged':rows===updated?'updated':'chosen';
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
    assert.equal(await queue.getByRole('button').count(),4);
    await button('关闭整理建议').click();
    await config.getByRole('button',{name:'整理一次'}).waitFor();
    assert.equal(step,0,'skip and close must not resolve a group');
  }
  async function fromPage() {
    const signal=page.getByRole('region',{name:'已确认记忆的整理提示'});
    await signal.getByText('4 组已确认记忆可整理').waitFor();
    assert.match(await signal.innerText(),/1 组重复.*1 组互补.*1 组冲突.*1 组依据更新/);
    const waiting=page.getByRole('button',{name:'个人偏好待确认 1',exact:true});
    await waiting.waitFor();
    const saved=page.locator('.memory .memrow');
    assert.equal(await saved.count(),8);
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
    const radios=panel.getByRole('radio');
    await item(3).click();
    const evidence=panel.getByRole('region',{name:'本组建议'});
    await evidence.getByText('依据更新',{exact:true}).waitFor();
    await evidence.getByText('产品讨论群',{exact:true}).waitFor();
    await evidence.getByText(/^原有记录 · 来自/).waitFor();
    await evidence.getByText(/^新增依据 · 来自/).waitFor();
    assert.doesNotMatch(await evidence.innerText(),/冲突|验证状态|已验证|待验证|业务规则/);
    assert.equal(await evidence.getByText(original[6].text,{exact:true}).count(),2);
    assert.ok(await button('确认保留').isDisabled());
    await radios.last().check();
    await shot('evidence');
    await button('确认保留').click();
    await item(3).waitFor({state:'hidden'});
    await item(2).click();
    await radios.nth(1).waitFor();
    assert.equal(await radios.count(),2);
    await panel.getByText('全部会话',{exact:true}).waitFor();
    assert.doesNotMatch(await panel.innerText(),/验证状态|已验证|待验证|业务规则/);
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
    await panel.getByText('已合并 1 组 · 保留原样 1 组 · 已解决冲突 1 组 · 已核对依据 1 组').waitFor();
    await shot('organized');
    await button('返回记忆').click();
    await panel.waitFor({state:'hidden'});
    await signal.waitFor({state:'hidden'});
    await waiting.waitFor();
    await search.clear();
    await saved.getByText(text,{exact:true}).waitFor();
    assert.equal(await saved.count(),7);
    await saved.getByText(text,{exact:true}).click();
    const detail=page.getByRole('dialog',{name:'记忆详情',exact:true});
    await detail.locator(':focus').waitFor();
    await detail.getByRole('button',{name:'查看合并来源'}).click();
    await detail.getByText(/^2\. .* · 回复学习$/).waitFor();
    await detail.getByRole('button',{name:'关闭',exact:true}).click();
    await detail.waitFor({state:'hidden'});
    for(const row of original.slice(2,6))assert.equal(await saved.getByText(row.text,{exact:true}).count(),1);
    const matching=saved.filter({hasText:original[6].text});
    assert.equal(await matching.count(),2);
    assert.equal(await matching.filter({hasText:'已停用'}).count(),1);
    assert.match(await saved.filter({hasText:original[4].text}).innerText(),/已停用/);
    assert.doesNotMatch(await saved.filter({hasText:original[5].text}).innerText(),/已停用/);
    assert.match(await saved.filter({hasText:original[5].text}).innerText(),/全部会话/);
  }
  return {project,list,organize,resolve,fromConfig,fromPage};
}
