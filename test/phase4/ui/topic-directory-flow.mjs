// The archived ClientService intentionally has no topic API. Supply the
// native read shapes and run the production Vue components. Rust fixtures
// independently exercise visibility, SQLite queries and search watermarks.
import assert from 'node:assert/strict';
import { join } from 'node:path';

export function topicFixture(snapshot, primary, messages, reads, clock) {
  const other = {...primary, chatId:'oc_release', name:'版本发布群', chatMode:'group', groupMessageType:'thread', takenOver:false};
  snapshot.chats.push(other);
  const chatIds=[primary.chatId,other.chatId];
  const since=clock-3*86400000;
  snapshot.readGrants=[{scope:'global',automatic:true,decision:'allowed',grantId:'topic-grant',chatIds,
    accountAlias:snapshot.connection.accountAlias,revision:snapshot.revision,approvedAtMs:since,
    earliestReadSec:Math.floor(since/1000),expiresAtMs:null,maxWindowsPerChat:null,maxMessagesPerWindow:100,
    maxRequestsPerWindow:4,minIntervalMs:30000,usage:[]}];
  snapshot.runtime.inbox={recentIds:chatIds,lastReadMs:clock,lastDiscoveryMs:clock,error:null};
  snapshot.runtime.mentionInbox={enabled:true, granted:true, chatIds, status:'ready',lastCheckMs:Date.now()};
  snapshot.connection.scopeGranted.push('search:message');
  Object.assign(messages[0],{mentionBackfill:true,mentionedMe:true});
  const titles=['桌面端灰度发布安排','更新说明最后校对','测试报告确认','首日监控指标','发布窗口调整','各渠道安装包','多设备切换体验','客服常见问题整理'];
  const replies=['@我 第一批数据齐了，可以扩大范围吗？','一起核对一下更新文案。','已签字。','先看崩溃率和启动耗时。','发布会改在周四。','两份安装包都已归档。','手机登录后会退出吗？','我来整理问题。'];
  const rows=titles.map((threadTitle,i)=>({
    chatId:other.chatId,threadId:'omt_'+i,threadTitle,messageId:'om_release_'+i,
    text:replies[i],createTimeMs:clock-1000-i*60000,source:i===7?'self_unattributed':'peer',
    msgType:'text',senderName:i===7?'我':'叶宁',mentionedMe:i===0,mentionBackfill:i===0,
  }));
  Object.assign(rows[5],{threadTitle:'',rootId:'om_expired',mentionBackfill:true,mentionedMe:true});
  for(let i=1;i<=32;i++) rows.push({...rows[6],messageId:'om_old_'+i,
    text:i===32?'更新后需要重新登录吗？':'第 '+i+' 轮测试',createTimeMs:clock-600000-i*1000});
  return ({method,params:p,expectedRevision})=>{
    if(method==='reading.mentions'){
      assert.equal(typeof expectedRevision,'number');
      assert.deepEqual(Object.keys(p),['enabled']);
      Object.assign(snapshot.runtime.mentionInbox,{enabled:p.enabled,status:p.enabled?'ready':'off'});
      return snapshot;
    }
    assert.equal(expectedRevision,undefined);
    const current=p.chatId===primary.chatId?messages:rows;
    assert.ok([primary.chatId,other.chatId].includes(p.chatId));
    const term=p.query?.toLowerCase();
    const hit=m=>term && (m.text+' '+m.senderName).toLowerCase().includes(term);
    if(method==='data.messages'){
      reads.push(p.threadId);
      const all=current.filter(m=>!p.threadId||p.threadId===m.threadId);
      const hits=all.filter(hit).reverse();
      const hitIndex=p.hitIndex??Math.max(hits.length-1,0);
      const hitMessageId=hits[hitIndex]?.messageId;
      const anchor=hitMessageId||p.anchorMessageId;
      const offset=anchor ? Math.floor(all.findIndex(m=>m.messageId===anchor)/p.limit)*p.limit : p.offset??0;
      assert.ok(offset>=0);
      return {messages:all.slice(offset,offset+p.limit),total:all.length,offset,hitIndex,hitCount:hits.length,hitMessageId};
    }
    assert.equal(method,'data.topics');
    assert.equal(p.limit,6);
    const topics=[];
    for (const [threadId,items] of Map.groupBy(current,m=>m.threadId)){
      const matches=items.filter(hit);
      const latest=items[0], m=matches[0]??latest;
      if(term&&!matches.length&&!m.threadTitle.includes(term))continue;
      topics.push({threadId,threadTitle:m.threadTitle,rootCreatedAtMs:m.threadTitle?clock-86400000*2:undefined,
        lastMessageAtMs:latest.createTimeMs,messageCount:items.length,
        senderName:m.senderName,snippet:m.text,messageId:m.messageId,hitCount:matches.length,
        mentionedMe:!!m.mentionedMe,participated:m.source==='self_unattributed',pending:current===messages});
    }
    const filters={all:topics,at:topics.filter(t=>t.mentionedMe),mine:topics.filter(t=>t.participated),pending:topics.filter(t=>t.pending)};
    const list=filters[p.filter];
    const offset=p.threadId ? Math.max(0,Math.floor(list.findIndex(t=>t.threadId===p.threadId)/p.limit)*p.limit) : p.offset;
    return {topics:list.slice(offset,offset+p.limit),total:list.length,offset,
      counts:Object.fromEntries(Object.entries(filters).map(([k,list])=>[k,list.length]))};
  };
}

export async function checkTopicDirectory(page,work) {
  const button=(name,scope=page)=>scope.getByRole('button',{name,exact:true});
  const select=async name=>{
    await page.getByRole('combobox',{name:'切换群聊'}).click();
    await page.getByRole('option').filter({hasText:name}).click();
  };
  const screenshot=async name=>{
    await page.screenshot({path:join(work,name+'.png'),animations:'disabled'});
    assert.ok(await page.locator('.vc-topic-workspace').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
  };
  const filter=async name=>button(name,page.getByRole('group',{name:'话题筛选'})).click();
  const shown=async title=>page.locator('.topic-head h2').filter({hasText:title}).waitFor();
  const search=page.getByRole('searchbox',{name:'在本群搜索话题、正文或发言人'});
  const editor=page.getByRole('textbox',{name:'回复草稿'});
  await page.locator('.history .caught').waitFor();
  await page.getByText('自动收集 运行中',{exact:true}).waitFor();
  await button('@我专项收信，已开启').click();
  await page.locator('.mention-scope').filter({hasText:'版本发布群'}).waitFor();
  await screenshot('topic-receipt');
  const toggle=page.getByRole('switch',{name:'开启专项收信'});
  await toggle.click();
  await button('@我专项收信，已关闭').waitFor();
  await toggle.click();
  await button('@我专项收信，已开启').waitFor();
  await button('查看本群 @我').click();
  await page.locator('.topic-pages').filter({hasText:'1 个话题'}).waitFor();
  await filter('待处理');
  await page.locator('.topic-pages').filter({hasText:'2 个话题'}).waitFor();
  await select('版本发布群');
  await shown('桌面端灰度发布安排');
  await page.locator('.history .caught').waitFor();
  assert.equal(await editor.count(),0,'same thread id in different groups must never borrow a draft');
  await screenshot('topic-group');
  await search.fill('安装包');
  await shown('话题 #5');
  await page.locator('.history .date').filter({hasText:'原帖不在当前可读范围内'}).waitFor();
  await page.locator('.history .msg.found').filter({hasText:'两份安装包'}).locator('.caught').waitFor();
  assert.equal(await editor.count(),0);
  await screenshot('topic-expired');
  await search.press('Escape');
  await page.locator('.topic-pages').filter({hasText:'8 个话题'}).waitFor();
  await filter('我参与的');
  await shown('客服常见问题整理');
  await filter('全部');
  await button('上一页').click();
  await shown('桌面端灰度发布安排');
  await button('下一页').click();
  await shown('多设备切换体验');
  await button('上一页').click();
  await shown('桌面端灰度发布安排');
  await search.fill('登录');
  const active=page.locator('.history .msg.found');
  await active.filter({hasText:'手机登录'}).waitFor();
  assert.equal(await page.locator('.topic-entry').count(),1);
  assert.equal(await active.locator('mark').first().innerText(),'登录');
  await button('上一条匹配消息').click();
  await active.filter({hasText:'重新登录'}).waitFor();
  await button('查看更新消息').waitFor();
  await screenshot('topic-search');
  await button('下一条匹配消息').click();
  await active.filter({hasText:'手机登录'}).waitFor();
  await search.fill('没有这个词');
  await page.getByText('没有匹配的话题',{exact:false}).first().waitFor();
  assert.equal(await editor.count(),0);
  await search.press('Escape');
  await shown('桌面端灰度发布安排');
  await select('产品反馈');
  await shown('发布安排');
  assert.equal(await editor.inputValue(),'周二下午发布。');
}
