import assert from 'node:assert/strict';
import { join } from 'node:path';

// The archived JS service has no pin command. Simulate its native IPC
// projection here and verify persistence independently in inbox/tests/pins.rs.
export function groupAccessFixture(page,work,initial) {
  const state=structuredClone(initial);
  const make=(chatId,name,extra={})=>({chatId,name,chatType:'group',chatMode:'group',selected:true,selectable:true,
    actions:{read_context:true},readMode:'inherit',decision:'allowed',expiresAtMs:null,...extra});
  const group=make('oc_temporary','夏季发布 · ＡＩ  应急协作群',{muted:true});
  const other=make('oc_short','演示临时群',{actions:{read_context:false},readMode:'off'});
  const latest=make('oc_active','设计评审组',{activity:{kind:'message',id:'om_new',unreadCount:3,
    preview:'本周五下午一起过一遍方案。',atMs:Date.now()}});
  const excluded=make('oc_excluded','已结束小组',{selected:false,decision:'denied'});
  state.chats=[other,latest,excluded];
  Object.assign(state.agent,{tasks:[],extraDecisions:[],approvals:[],policies:[],focus:{rules:[],count:0}});
  state.data.taskCount=0;
  state.runtime.inbox={recentIds:[latest.chatId],lastDiscoveryMs:Date.now(),nextPageToken:'mixed'};
  const grant=state.readGrants[0];
  Object.assign(grant,{chatIds:[latest.chatId],usage:[],collectionPaused:false});
  const calls=[],messages=[];
  function reply({method,params:p,expectedRevision}) {
    if (method==='snapshot') return state;
    if (method==='data.messages') {
      assert.notEqual(p.chatId,excluded.chatId);
      const rows=p.chatId===group.chatId?messages:[];
      return {messages:rows,total:rows.length};
    }
    assert.equal(expectedRevision,state.revision);
    calls.push({method,...p});
    if (method==='chats.discover') {
      const second=!!p.pageToken;
      assert.deepEqual(p,{chatType:'group',recent:true,...(second?{pageToken:'groups-next'}:{})});
      if (second) {
        state.chats.push(group);
        grant.chatIds.push(group.chatId);
        grant.usage.push({chatId:group.chatId,windowsUsed:0,lastStartedAtMs:null});
      }
      return {snapshot:state,page:{items:[second?group:latest],hasMore:true,nextPageToken:second?'groups-more':'groups-next'}};
    }
    if (method==='chats.pin') {
      assert.equal(p.chatId,group.chatId);
      if (p.hours) group.pinnedUntilMs=Date.now()+p.hours*3600000;
      else delete group.pinnedUntilMs;
    } else if (method==='reading.run') {
      assert.deepEqual(p,{chatId:group.chatId,grantId:grant.grantId});
      messages.push({chatId:group.chatId,messageId:'om_incident',msgType:'text',source:'peer',
        senderName:'林悦',text:'已完成灰度验证，今晚八点再同步一次。',createTimeMs:Date.now()});
      state.data.messageCount++;
      state.data.bodyCount++;
    } else assert.fail('Unexpected group action '+method);
    return state;
  }
  async function check() {
    const push=async s=>page.evaluate(value=>globalThis.pushState(value),s);
    const viewport=page.viewportSize();
    const button=name=>page.getByRole('button',{name,exact:true});
    const option=name=>page.getByRole('menuitem',{name,exact:true});
    const list=page.locator('.vc-list');
    const row=name=>list.locator('.vc-rows .row').filter({hasText:name});
    const title=page.locator('.detail-title h2');
    const search=list.getByRole('textbox',{name:'搜索联系人或群聊'});
    async function capture(name) {
      await page.locator('.vc-content>.vs-notice-banner button').evaluateAll(nodes=>nodes.forEach(n=>n.click()));
      assert.ok(await page.locator('.vc-workspace').evaluate(el=>
        [el,...el.querySelectorAll('.detail-title,.vc-lookup,.vc-rows,.vc-thread')].every(n=>n.scrollWidth<=n.clientWidth+1)));
      await page.screenshot({path:join(work,name+'.png'),animations:'disabled'});
    }
    await push(state);
    await button('已处理').click();
    await search.fill('演示');
    await button('在全部会话中查找').click();
    assert.equal(await search.inputValue(),'演示');
    await row(other.name).click();
    await button('清空搜索').click();
    await row(other.name).waitFor({state:'detached'});
    assert.equal(await title.innerText(),other.name);
    assert.equal(await button('从飞书收取群消息').count(),0);
    await search.fill('已结束');
    await button('查看排除设置').waitFor();
    assert.equal(await row(excluded.name).count(),0);
    await button('关注').click();
    const term='ai 应急';
    await list.getByRole('textbox',{name:'搜索关注群'}).fill(term);
    await button('在全部会话中查找').click();
    assert.equal(await search.inputValue(),term);
    await button('从飞书查找群聊').waitFor();
    await capture('group-lookup');
    assert.deepEqual(calls,[]);
    await button('从飞书查找群聊').click();
    await row(group.name).click();
    await button('继续查找群聊').waitFor();
    assert.deepEqual(calls.map(c=>c.method),['chats.discover','chats.discover']);
    await button('从飞书收取群消息').waitFor();
    await page.setViewportSize({width:1248,height:900});
    await button('临时置顶').click();
    await option('置顶 24 小时').waitFor();
    await capture('group-pin-menu');
    await option('置顶 24 小时').click();
    await button('已置顶').waitFor();
    await button('清空搜索').click();
    await list.locator('.section-name').filter({hasText:'临时置顶'}).waitFor();
    assert.deepEqual(await list.locator('.row-name').allTextContents(),[group.name,latest.name]);
    assert.equal(await row(group.name).locator('.unread-badge').count(),0);
    assert.equal(await list.locator('.tabs .vs-nav-count').count(),0);
    assert.deepEqual(calls.slice(2),[{method:'chats.pin',chatId:group.chatId,hours:24}]);
    await capture('group-pinned-empty');
    await button('从飞书收取群消息').click();
    await page.locator('.history .msg').filter({hasText:'已完成灰度验证'}).waitFor();
    await page.setViewportSize({width:960,height:700});
    state.preferences.appearance='dark';
    await push(state);
    await button('已置顶').press('Enter');
    await option('取消置顶').waitFor();
    await capture('group-pin-compact');
    await option('取消置顶').click();
    await row(group.name).waitFor({state:'detached'});
    assert.equal(await title.textContent(),group.name);
    await button('临时置顶').click();
    await option('置顶 2 小时').click();
    await row(group.name).waitFor();
    group.pinnedUntilMs=Date.now()+1100;
    await push(state);
    await row(group.name).waitFor({state:'detached'});
    assert.equal(await title.textContent(),group.name);
    assert.deepEqual(calls.map(c=>c.method),['chats.discover','chats.discover','chats.pin','reading.run','chats.pin','chats.pin']);
    assert.deepEqual(calls.filter(c=>c.method==='chats.pin').map(c=>c.hours),[24,0,2]);
    assert.equal(state.agent.focus.rules.length,0);
    await page.setViewportSize(viewport);
  }
  return {check,reply};
}
