// The archived ClientService intentionally has no topic API. Supply the
// native read shapes and run the production Vue components. Rust fixtures
// independently exercise visibility, SQLite queries and search watermarks.
import assert from 'node:assert/strict';
import { join } from 'node:path';

const announcement='网关模型上新和KW限免公告';
const firstLine='1、正式上线 Kimi K3.2 Flash，LiteLLM 与 Kippieswork 同步上新。';
const secondLine='2、部分模型限时免费一周（12.31–1.08）。';
export function topicFixture(snapshot, primary, messages, reads, clock) {
  const other = {...primary, chatId:'oc_release', name:'版本发布群', chatMode:'group', groupMessageType:'thread',
    takenOver:false, muted:true, activity:undefined};
  const muted = {...other,chatId:'oc_notice',name:'产品通知群',groupMessageType:'chat',
    activity:{kind:'message',id:'om_notice',atMs:clock-1000,unreadCount:1,
      senderName:'叶宁',preview:'<font color="gray">灰度发布提醒</font>'}};
  snapshot.chats.push(other,muted);
  const chatIds=[primary.chatId,other.chatId,muted.chatId];
  const since=clock-3*86400000;
  snapshot.readGrants=[{scope:'global',automatic:true,decision:'allowed',grantId:'topic-grant',chatIds,
    accountAlias:snapshot.connection.accountAlias,revision:snapshot.revision,approvedAtMs:since,
    earliestReadSec:Math.floor(since/1000),expiresAtMs:null,maxWindowsPerChat:null,maxMessagesPerWindow:100,
    maxRequestsPerWindow:4,minIntervalMs:30000,usage:[]}];
  snapshot.runtime.inbox={recentIds:chatIds,lastReadMs:clock,lastDiscoveryMs:clock,error:null};
  snapshot.runtime.mentionInbox={enabled:true, granted:true, chatIds:[primary.chatId,other.chatId], status:'ready',lastCheckMs:Date.now()};
  snapshot.connection.scopeGranted.push('search:message');
  Object.assign(messages[0],{mentionBackfill:true,mentionedMe:true});
  const titles=['桌面端灰度发布安排','更新说明最后校对',announcement,'首日监控指标','发布窗口调整','各渠道安装包','多设备切换体验','客服常见问题整理'];
  const replies=['@我 第一批数据齐了，可以扩大范围吗？','一起核对一下更新文案。','已签字。','先看崩溃率和启动耗时。','发布会改在周四。','两份安装包都已归档。','手机登录后会退出吗？','我来整理问题。'];
  const rows=titles.map((threadTitle,i)=>({
    chatId:other.chatId,threadId:'omt_'+i,threadTitle,messageId:'om_release_'+i,
    text:replies[i],createTimeMs:clock-1000-i*60000,source:i===7?'self_unattributed':'peer',
    msgType:'text',senderName:i===7?'我':'叶宁',mentionedMe:i===0,mentionBackfill:i===0,
  }));
  // The native topic projection is independently tested against this post in
  // inbox/data/tests.rs. History keeps its formatting, even across a search hit.
  Object.assign(rows[2],{msgType:'post',text:undefined,
    richText:'<b>'+announcement+'</b>\n'+firstLine.replace('Kimi K3.2 Flash','<strong>Kimi K3.2 Flash</strong>')
      +'\n<font color="gray">'+secondLine+'</font>'});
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
    assert.ok(chatIds.includes(p.chatId));
    const current=p.chatId===primary.chatId?messages:p.chatId===other.chatId?rows:[];
    const term=p.query?.toLowerCase();
    const body=m=>m===rows[2]?firstLine+' '+secondLine:m.text;
    const hit=m=>term && (body(m)+' '+m.senderName).toLowerCase().includes(term);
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
        senderName:m.senderName,snippet:m.messageId==='om_release_1'?'<font color="gray">'+m.text+'</font>':body(m),
        messageId:m.messageId,hitCount:matches.length,
        mentionedMe:!!m.mentionedMe,participated:m.source==='self_unattributed',
        pending:snapshot.agent.tasks.some(t=>t.chatId===p.chatId && t.threadId===threadId && t.status==='waiting_owner')});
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
  const list=page.locator('.vc-workspace > .vc-list');
  const chat=name=>list.locator('.vc-rows .row').filter({hasText:name});
  const chats=list.getByRole('textbox',{name:'搜索联系人或群聊'});
  const bar=page.locator('.topic-bar');
  const index=page.locator('.topic-index');
  const entry=title=>index.locator('.topic-entry').filter({hasText:title});
  const search=index.getByRole('searchbox',{name:'在本群搜索话题、正文或发言人'});
  const editor=page.getByRole('textbox',{name:'回复草稿'});
  const active=page.locator('.history .msg.found');
  const shown=async title=>bar.locator('.topic-name').filter({hasText:title}).waitFor();
  const total=async n=>index.locator('.topic-pages').filter({hasText:n+' 个话题'}).waitFor();
  const filter=async name=>button(name,index.getByRole('group',{name:'话题筛选'})).click();
  const closed=async()=>index.waitFor({state:'detached'});
  const open=async()=>{
    await button('本群话题',bar).click();
    await search.waitFor();
    assert.ok(await chats.isVisible());
  };
  const choose=async title=>{
    await entry(title).click();
    await closed();
    await shown(title);
  };
  const screenshot=async name=>{
    await page.screenshot({path:join(work,name+'.png'),animations:'disabled'});
    assert.ok(await page.locator('.vc-workspace').evaluate(el=>
      [el,...el.querySelectorAll('.vc-list,.vc-thread,.topic-bar,.topic-index')].every(n=>n.scrollWidth<=n.clientWidth+1)));
  };

  await page.locator('.history .caught').waitFor();
  await page.getByText('自动收集 运行中',{exact:true}).waitFor();
  const rail=await list.boundingBox();
  await open();
  await filter('@我');
  await total(1);
  await filter('待处理');
  await total(2);
  await search.fill('采购');
  await total(1);
  await entry('采购流程').waitFor();
  await shown('发布安排');
  assert.equal(await editor.inputValue(),'周二下午发布。','browsing results must not switch the active draft');
  assert.deepEqual(await list.boundingBox(),rail,'opening the topic directory must leave the conversation list in place');
  await search.press('Escape');
  await total(2);
  assert.equal(await search.inputValue(),'');
  await search.press('Escape');
  await closed();
  await page.keyboard.press('Meta+f');
  await search.waitFor();
  assert.ok(await search.evaluate(el=>el===document.activeElement));
  await page.locator('.detail-title h2').click();
  await closed();
  assert.equal(await editor.inputValue(),'周二下午发布。');

  // A muted group with activity and a quiet one without any activity are
  // both searchable. Neither should become a normal unread or pending row.
  assert.equal(await chat('产品通知群').count(),0);
  assert.equal(await chat('版本发布群').count(),0);
  await chats.fill('产品');
  const notice=chat('产品通知群');
  await notice.waitFor();
  assert.equal(await notice.locator('.unread-badge').count(),0);
  const preview=await notice.locator('.row-summary').innerText();
  assert.match(preview,/灰度发布提醒/);
  assert.doesNotMatch(preview,/<\/?font/);
  await chats.fill('');
  await notice.waitFor({state:'detached'});
  assert.deepEqual(await list.locator('.row-name').allTextContents(),['产品反馈']);
  assert.equal(await editor.inputValue(),'周二下午发布。');
  await chats.fill('版本');
  const release=chat('版本发布群');
  await release.waitFor();
  assert.equal(await release.locator('.unread-badge').count(),0);
  await release.click();
  await page.locator('.detail-title h2').filter({hasText:'版本发布群'}).waitFor();
  await page.locator('.history .topic-link').filter({hasText:'桌面端灰度发布安排'}).waitFor();
  assert.equal(await editor.count(),0);
  await open();
  await total(8);
  assert.equal(await search.inputValue(),'');
  assert.match(await button('本群话题',bar).innerText(),/8/);
  assert.equal(await entry('桌面端灰度发布安排').locator('strong').innerText(),'桌面端灰度发布安排');
  const snippet=await entry('更新说明最后校对').locator('.topic-preview').innerText();
  assert.match(snippet,/一起核对一下更新文案。/);
  assert.doesNotMatch(snippet,/<\/?font/);
  const viewport=page.viewportSize();
  await page.setViewportSize({width:1248,height:900});
  await screenshot('topic-directory');
  await choose('桌面端灰度发布安排');
  await page.locator('.history .caught').waitFor();
  assert.equal(await editor.count(),0,'same thread id in different groups must never borrow a draft');
  await screenshot('topic-group');
  await open();
  const selected=entry('桌面端灰度发布安排');
  assert.equal(await selected.getAttribute('aria-current'),'true');
  assert.ok(await selected.locator('svg').isVisible());
  await screenshot('topic-selected');
  const news=entry(announcement);
  assert.equal(await news.locator('strong').innerText(),announcement);
  const previewLine=await news.locator('.topic-preview').innerText();
  assert.ok(previewLine.includes(firstLine) && !previewLine.includes(announcement));
  await choose(announcement);
  const bubble=page.locator('.history .msg .bubble').filter({hasText:announcement});
  await bubble.waitFor();
  assert.equal(await bubble.locator('strong').first().innerText(),announcement);
  assert.equal(await bubble.innerText(),[announcement,firstLine,secondLine].join('\n'));
  await screenshot('topic-rich-closed');
  await open();
  assert.equal(await news.getAttribute('aria-current'),'true');
  await screenshot('topic-rich-open');
  await search.fill('正式上线   Kimi');
  await total(1);
  assert.equal(await news.locator('.topic-preview mark').innerText(),'正式上线 Kimi');
  await choose(announcement);
  await active.locator('mark').first().waitFor();
  assert.equal((await active.locator('mark').allTextContents()).join(''),'正式上线 Kimi');
  await button('结束话题搜索').click();
  await page.locator('.topic-hitbar').waitFor({state:'detached'});
  await page.setViewportSize(viewport);
  await open();
  await total(8);
  assert.equal(await search.inputValue(),'');
  const bounds=await index.boundingBox();
  assert.ok(bounds && bounds.y+bounds.height<=viewport.height && bounds.x+bounds.width<=viewport.width);
  await screenshot('topic-compact');
  assert.equal(await index.locator('.topic-entry').count(),6);
  assert.ok(await index.locator('.topic-results').evaluate(el=>el.scrollHeight<=el.clientHeight+1),
    'the complete page of six topics should fit above the paging controls at 960 by 700');
  await button('本群话题',bar).click();
  await closed();
  await open();
  await choose('桌面端灰度发布安排');

  await open();
  await search.fill('安装包');
  await total(1);
  await shown('桌面端灰度发布安排');
  await search.press('Enter');
  await closed();
  await shown('话题 #5');
  await page.locator('.history .date').filter({hasText:'原帖不在当前可读范围内'}).waitFor();
  await active.filter({hasText:'两份安装包'}).locator('.caught').waitFor();
  assert.equal(await editor.count(),0);
  await screenshot('topic-expired');
  await open();
  assert.equal(await search.inputValue(),'安装包');
  await search.press('Escape');
  await total(8);
  await filter('我参与的');
  await total(1);
  await shown('话题 #5');
  await choose('客服常见问题整理');
  await open();
  await filter('全部');
  await total(8);
  await button('上一页',index).click();
  await entry('桌面端灰度发布安排').waitFor();
  await shown('客服常见问题整理');
  await button('下一页',index).click();
  await entry('多设备切换体验').waitFor();
  await shown('客服常见问题整理');
  await choose('多设备切换体验');
  await open();
  await button('上一页',index).click();
  await choose('桌面端灰度发布安排');
  await open();
  await search.fill('登录');
  await total(1);
  assert.equal(await index.locator('.topic-entry').count(),1);
  await shown('桌面端灰度发布安排');
  await choose('多设备切换体验');
  await active.filter({hasText:'手机登录'}).waitFor();
  assert.equal(await active.locator('mark').first().innerText(),'登录');
  await button('上一条匹配消息').click();
  await active.filter({hasText:'重新登录'}).waitFor();
  await button('查看更新消息').waitFor();
  await screenshot('topic-search');
  await button('下一条匹配消息').click();
  await active.filter({hasText:'手机登录'}).waitFor();
  await open();
  await search.fill('没有这个词');
  await index.getByText('没有匹配的话题',{exact:false}).waitFor();
  assert.equal(await editor.count(),0);
  await active.filter({hasText:'手机登录'}).waitFor();
  await search.press('Escape');
  await total(8);
  await search.press('Escape');
  await closed();
  await chats.fill('');
  await release.waitFor({state:'detached'});
  await shown('多设备切换体验');
  assert.equal(await page.locator('.detail-title h2').innerText(),'版本发布群','clearing search must keep the explicitly opened conversation');
  await chat('产品反馈').click();
  await shown('发布安排');
  assert.equal(await editor.inputValue(),'周二下午发布。');
}

export async function checkMentionInbox(page,work,snapshot) {
  const dialog=page.getByRole('dialog');
  const button=name=>dialog.getByRole('button',{name,exact:true});
  const settings=async()=>{
    await page.locator('.vs-side-bottom .vs-connection').click();
    await dialog.getByRole('button',{name:/收信授权/}).click();
  };
  await settings();
  await button('@我专项收信，已开启').click();
  await dialog.locator('.mention-scope').filter({hasText:'版本发布群'}).waitFor();
  await page.screenshot({path:join(work,'topic-receipt.png'),animations:'disabled'});
  const toggle=dialog.getByRole('switch',{name:'开启专项收信'});
  await toggle.click();
  await button('@我专项收信，已关闭').waitFor();
  await toggle.click();
  await button('@我专项收信，已开启').waitFor();
  await button('关闭').click();
  await dialog.waitFor({state:'hidden'});

  // Losing the optional grant leaves only the explicit message search
  // permission selected. The user must still consent before authorization.
  snapshot.runtime.mentionInbox.granted=false;
  snapshot.runtime.mentionInbox.status='needs_authorization';
  snapshot.connection.scopeGranted=snapshot.connection.scopeGranted.filter(s=>s!=='search:message');
  await page.evaluate(s=>globalThis.pushState(s),snapshot);
  await settings();
  await button('@我专项收信，待授权').click();
  await button('授权搜索消息').click();
  await dialog.getByText('@我专项收信',{exact:true}).waitFor();
  assert.equal(await dialog.getByRole('checkbox',{checked:true}).count(),1);
  assert.equal(await button('前往飞书授权').isDisabled(),true);
  await page.screenshot({path:join(work,'topic-authorization.png'),animations:'disabled'});
}
