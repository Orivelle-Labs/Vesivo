// Run after the frontend build and cargo fetch. Exercise Tauri's pinned drag
// script against the real DOM, stopping at IPC so the test never moves a window.
import assert from 'node:assert/strict';
import { globSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';

const dist = resolve(process.env.VESIVO_UI_DIST || 'dist');
const version = readFileSync('Cargo.lock','utf8').match(/^name = "tauri"\r?\nversion = "([^"]+)"/m)[1];
const homes = [process.env.CARGO_HOME, '.local/cargo-home', join(homedir(),'.cargo')].filter(Boolean);
const script = homes.flatMap(cwd => globSync('registry/src/*/tauri-'+version+'/src/window/scripts/drag.js',{cwd})
  .map(file => join(cwd,file)))[0];
assert.ok(script, 'Tauri '+version+' source required in CARGO_HOME');
const drag = readFileSync(script,'utf8');
const state = JSON.parse(readFileSync('crates/vesivo-core/src/oracle.json','utf8')).snapshot;
const now = Date.now();
Object.assign(state.connection,{accountAlias:'fixture',displayName:'林青',identityState:'verified',readReady:true,independentStorageAccepted:true});
state.preferences.automaticUpdates=false;
state.runtime.externalProfile.state='ready';
state.chats=[{chatId:'room',name:'设计评审群',chatType:'group',selected:true,selectable:true,decision:'allowed',
  actions:{read_context:true},activity:{kind:'message',unreadCount:1,atMs:now}}];
state.data.memoryCount=1;
state.agent.memories=[{memoryId:'note',chatId:'room',scope:'chat',allowedChatIds:['room'],category:'knowledge',
  text:'每周五下午开项目评审会。',source:{type:'scheduled'},updatedAtMs:now}];

function desktop(snapshot) {
  const message={messageId:'one',chatId:'room',createTimeMs:Date.now(),msgType:'text',source:'peer',senderName:'周航',text:'这里的消息正文可以选中复制。'};
  window.isTauri=true;
  window.windowCommands=[];
  window.__TAURI_INTERNALS__={
    transformCallback:()=>1,
    invoke:async (command,args)=>{
      if(command.startsWith('plugin:window|')) return window.windowCommands.push(command);
      if(command.startsWith('plugin:event|') || command==='menubar_publish') return;
      const {requestId,method}=args.request;
      const responses={
        snapshot,'data.messages':{messages:[message],total:1},'agent.focusList':{items:[],days:[],more:false},
        'diagnostics.list':{version:1,settings:{enabled:true,days:7},records:[]},
      };
      if (!(method in responses)) throw Error('Unexpected call: '+method);
      return {ok:true,requestId,revision:snapshot.revision,data:responses[method]};
    },
  };
}

const scratch=resolve('.local/test-results');
mkdirSync(scratch,{recursive:true});
const tmp=mkdtempSync(join(scratch,'window-drag-'));
let context;
try {
  context=await chromium.launchPersistentContext(join(tmp,'profile'),{
    executablePath:process.env.VESIVO_UI_CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    headless:true,reducedMotion:'reduce',env:{...process.env,HOME:tmp,TMPDIR:tmp},
    args:['--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-breakpad'],
  });
  await context.route('**/*', route=>{
    const {origin,pathname}=new URL(route.request().url());
    if (!['https://vesivo.test','http://tauri.localhost'].includes(origin) ||
        !/^\/(assets\/[\w.-]+\.(js|css|svg|webp))?$/.test(pathname)) return route.abort();
    return route.fulfill({path:join(dist,pathname==='/'?'index.html':pathname)});
  });
  const page=context.pages()[0], errors=[];
  page.setDefaultTimeout(4000);
  page.on('pageerror',e=>errors.push(e.message));
  await page.addInitScript(desktop,state);
  await page.addInitScript({content:drag.replace('__TEMPLATE_os_name__',`(location.hostname==='tauri.localhost'?'windows':'macos')`)});
  const el=selector=>page.locator(selector).first();
  const nav=name=>el('a[href="#/'+name+'"]').click();
  const commands=()=>page.evaluate(()=>window.windowCommands.splice(0));
  async function move(selector,x=.5,y=.5) {
    const rect=await el(selector).boundingBox();
    assert.ok(rect,selector);
    const left=rect.x+rect.width*x, top=rect.y+rect.height*y;
    await page.mouse.move(left,top);
    await page.mouse.down();
    await page.mouse.move(left+45,top,{steps:3});
    await page.mouse.up();
  }
  async function handle(selector,x,y) {
    assert.deepEqual(await commands(),[],'an intervening control moved the window');
    await move(selector,x,y);
    assert.deepEqual(await commands(),['plugin:window|start_dragging'],selector);
    assert.equal(await page.evaluate(()=>getSelection().toString()),'',selector);
  }
  async function pageHeader(title,firstPanel) {
    await handle(title);
    await handle('.vs-content',.5,.01);
    const panel=await el(firstPanel).boundingBox(), main=await el('.vs-content').boundingBox();
    // The gap just above the first card belongs to the same title bar.
    await handle('.vs-content',.5,(panel.y-main.y-4)/main.height);
  }
  async function copy(selector) {
    await el(selector).scrollIntoViewIfNeeded();
    const point=await el(selector).evaluate(node=>{
      const range=document.createRange();
      range.selectNodeContents(node);
      const r=range.getClientRects()[0];
      return [r.left+2,r.top+r.height/2];
    });
    await page.mouse.move(...point);
    await page.mouse.down();
    await page.mouse.move(point[0]+72,point[1],{steps:5});
    await page.mouse.up();
    assert.ok(await page.evaluate(()=>getSelection().toString().length>1),selector);
    assert.deepEqual(await commands(),[],selector);
    await page.evaluate(()=>getSelection().removeAllRanges());
  }
  for (const [width,height] of [[1248,900],[960,700]]) {
    await page.setViewportSize({width,height});
    await page.goto('https://vesivo.test/#/overview');
    await handle('.vs-brand-mark');
    await handle('.vs-brand span');
    await handle('.vs-sidebar',.5,.59);
    await handle('.vs-side-bottom',.5,.2);
    await handle('.vo .greeting h1');
    await handle('.vo .date span');
    await handle('.vo header',.8,.15);
    await el('.controls .manage').click();
    await handle('.vs-modal-title');
    await el('.vs-dialog-close').click();
    await nav('conversations');
    await handle('.list-title h1');
    for(const part of ['.vc-avatar','h2','.tag','small']) await handle('.detail-title '+part);
    await copy('.history .bubble');
    await page.getByRole('button',{name:'关注',exact:true}).click();
    await handle('.focus-feed .detail-title h2');
    await nav('tasks');
    await handle('.vt .head h1');
    const input=el('.vt .search input');
    await input.fill('可选中的搜索文字');
    await move('.vt .search input',.05);
    assert.ok(await input.evaluate(i=>i.selectionEnd>i.selectionStart));
    assert.deepEqual(await commands(),[]);
    await nav('memory');
    await pageHeader('.memory .head h1','.study-track');
    await el('.memrow').click();
    await handle('.memory-detail .dlg-title h2');
    await copy('.memory-body');
    await el('.memory-detail .cross').click();
    await nav('settings');
    await pageHeader('.vs-settings h1','.vs-models');
    await el('.diagnostics-entry').click();
    await handle('.vd .headrow h2');
    await el('.vd .close').click();
    await el('.vs-content').evaluate(node=>node.scrollTop=node.scrollHeight);
    await handle('.vs-statusbar');
    await el('.vs-version-link').click();
    assert.deepEqual(await commands(),[]);
    assert.deepEqual(errors,[]);
    console.log('Window drag targets, controls, search and text selection passed at',width,height);
  }
  await page.goto('http://tauri.localhost/#/memory');
  await el('.vs-windows .memory .head').waitFor();
  await move('.memory .head h1');
  await move('.vs-sidebar',.5,.59);
  await move('.vs-statusbar');
  assert.deepEqual(await commands(),[]);
  assert.equal(await page.locator('[data-tauri-drag-region="deep"]').count(),0);
  await handle('.vs-brand-mark');
  assert.deepEqual(errors,[]);
  console.log('Windows keeps the existing drag regions.');
} finally {
  await context?.close();
  rmSync(tmp,{recursive:true,force:true});
}
