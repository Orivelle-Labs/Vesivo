import assert from 'node:assert/strict';
import { join } from 'node:path';

// The archived service has no diagnostic history. Exercise the built Vue
// controls against the native projection without starting a second analysis.
export function focusRecoveryFixture(page,work,initial) {
  const state=structuredClone(initial);
  const rule=state.agent.focus.rules.find(r=>r.chatId==='oc_group');
  state.chats.find(c=>c.chatId===rule.chatId).muted=true;
  const reason='模型服务暂时不可用，请稍后重试。';
  const failure={id:'analysis',module:'关注',task:'关注分析',title:'关注分析未完成',lead:reason,text:'请核对失败步骤，可在对应群的「关注」中手动重试。',
    number:'FE01-DA01',warn:true,result:'模型服务暂时不可用',code:'model_service',date:'2026-12-25',at:'13:02:00',zone:'UTC+08:00',cost:'1.4 秒',
    fields:[['Vesivo','开发版'],['模型服务','HTTP 503'],['结果代码','model_service']],
    trail:[['13:02:00.000','检查处理范围','已通过','ok'],['13:02:00.010','读取关注消息','已读取','ok'],
      ['13:02:01.400','请求模型','模型服务暂时不可用','warn']],summary:'关注分析未完成'};
  const retry={...failure,id:'retry',task:'重试关注分析',title:'重试关注分析已完成',result:'已完成',code:'ok',warn:false,number:'F02'};
  const other={...retry,id:'other',module:'任务',task:'整理任务',number:'T01'};
  const logs={version:'v1',settings:{enabled:true,days:7},records:[other,retry,failure]};
  Object.assign(rule,{pending:1,failed:1,failure:{reason,diagnosticId:failure.id}});
  const attempts=[];
  function reply({method,params}) {
    if (method==='snapshot') return state;
    if (method==='agent.focusList') return {items:[],days:[],more:false};
    if (method==='diagnostics.list') return logs;
    if (method==='diagnostics.clear') {
      assert.deepEqual(params,{version:logs.version,confirm:true});
      logs.records=[];
      delete rule.failure.diagnosticId;
      return logs;
    }
    if (method==='agent.focusManage') {
      attempts.push(params);
      rule.failed=0;
      delete rule.failure;
      return state;
    }
  }
  const button=name=>page.getByRole('button',{name,exact:true});
  const group=page.locator('.vc-rows .row').filter({hasText:'产品讨论群'});
  const summary=group.locator('.row-summary');
  const warning=group.getByText('分析中断',{exact:true});
  const push=()=>page.evaluate(s=>globalThis.pushState(s),state);
  async function checkTone(selected) {
    await page.mouse.move(0,0);
    assert.equal(await group.getAttribute('aria-pressed'),String(selected));
    const tone=await warning.evaluate(async el=>{
      const row=el.closest('.row'),bg=row.classList.contains('chosen')?row:row.closest('.vc-list');
      // Selection animates from the previous hover color, including its alpha.
      await Promise.allSettled(row.getAnimations().map(a=>a.finished));
      const color=getComputedStyle(el).color;
      const luminance=rgb=>rgb.match(/[0-9.]+/g).slice(0,3).reduce((sum,v,i)=>{
        const x=Number(v)/255;
        return sum+[.2126,.7152,.0722][i]*(x<=.04045?x/12.92:((x+.055)/1.055)**2.4);
      },0);
      const a=luminance(color),b=luminance(getComputedStyle(bg).backgroundColor);
      // Compare the icon with the text itself, not the taller line box.
      const label=document.createRange();
      label.selectNodeContents(el.lastChild);
      const mid=rect=>rect.top+rect.height/2;
      const offset=mid(el.querySelector('svg').getBoundingClientRect())-mid(label.getBoundingClientRect());
      return {color,offset,background:getComputedStyle(bg).backgroundColor,normal:getComputedStyle(el.parentElement).color,
        contrast:(Math.max(a,b)+.05)/(Math.min(a,b)+.05)};
    });
    assert.notEqual(tone.color,tone.normal);
    assert.ok(Math.abs(tone.offset)<=.5,JSON.stringify(tone));
    assert.ok(tone.contrast>=4.5,JSON.stringify(tone));
    return tone.color;
  }
  async function check() {
    const viewport=page.viewportSize(), dialog=page.getByRole('dialog');
    const banner=page.locator('.focus-failure');
    await page.locator('.vs-notice-banner').waitFor({state:'hidden'});
    await push();
    await banner.getByText('1 条消息未完成分析',{exact:true}).waitFor();
    assert.equal(await warning.locator('svg[aria-hidden=true]').count(),1);
    assert.equal(await summary.innerText(),'分析中断');
    assert.doesNotMatch(await group.innerText(),/查看详情|免打扰/);
    await button('关注设置').click();
    await dialog.getByText('免打扰',{exact:true}).waitFor();
    await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await dialog.waitFor({state:'hidden'});
    assert.equal(await banner.getByText(reason,{exact:true}).count(),1);
    assert.doesNotMatch(await page.locator('.focus-feed').innerText(),/未自动重试|暂无关注动态/);
    for (const theme of ['light','dark']) {
      if (theme==='dark') await page.setViewportSize({width:960,height:700});
      await page.emulateMedia({colorScheme:theme});
      await page.waitForFunction(t=>document.documentElement.dataset.vsTheme===t,theme);
      await button('全部关注').click();
      await page.getByText('1 个群有消息未完成分析',{exact:true}).waitFor();
      const color=await checkTone(false);
      await group.click();
      await button('查看诊断').waitFor();
      assert.equal(await checkTone(true),color);
      assert.ok(await banner.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
      await page.screenshot({path:join(work,'focus-interrupted-'+theme+'.png'),animations:'disabled'});
    }
    await button('查看诊断').click();
    await dialog.getByRole('heading',{name:'关注分析未完成',exact:true}).waitFor();
    assert.deepEqual(await dialog.locator('.stage.warn b').allTextContents(),['请求模型']);
    await dialog.getByRole('button',{name:/技术信息/}).click();
    await dialog.getByText('HTTP 503',{exact:true}).waitFor();
    await dialog.getByRole('button',{name:/技术信息/}).click();
    await dialog.getByRole('combobox',{name:'按功能筛选'}).click();
    await dialog.getByRole('option',{name:'关注',exact:true}).click();
    assert.deepEqual(await dialog.locator('.event-name').allTextContents(),['重试关注分析','关注分析']);
    await dialog.getByRole('checkbox',{name:'仅看异常'}).check();
    assert.deepEqual(await dialog.locator('.event[aria-pressed=true] .event-name').allTextContents(),['关注分析']);
    assert.ok(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await page.screenshot({path:join(work,'focus-diagnostic.png'),animations:'disabled'});
    await button('清空日志').click();
    await button('清空全部记录').click();
    await dialog.getByText('暂无诊断记录').waitFor();
    await button('关闭').click();
    await dialog.waitFor({state:'hidden'});
    await button('查看诊断').waitFor({state:'hidden'});
    await banner.getByText(reason,{exact:true}).waitFor();
    assert.deepEqual(attempts,[]);
    delete rule.failure;
    state.runtime.paused=true;
    await push();
    assert.ok(await button('重试分析').isDisabled());
    assert.equal(await button('查看诊断').count(),0);
    state.runtime.paused=false;
    rule.active=false;
    await push();
    await warning.waitFor();
    assert.ok(await button('重试分析').isDisabled());
    assert.deepEqual(attempts,[]);
    rule.active=true;
    await push();
    await button('重试分析').click();
    await banner.waitFor({state:'hidden'});
    assert.deepEqual(attempts,[{chatId:rule.chatId,action:'retry'}]);
    assert.equal(await summary.innerText(),'有 1 条待分析');
    assert.doesNotMatch(await group.innerText(),/免打扰/);
    rule.pending=0;
    await push();
    assert.equal(await summary.innerText(),rule.instruction);
    await page.emulateMedia({colorScheme:'light'});
    await page.setViewportSize(viewport);
  }
  return {reply,check};
}
