// Exercise the production bundle with a private Chrome profile and synthetic IPC.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve, join, extname, sep } from 'node:path';
import { chromium } from '@playwright/test';

const dist = resolve('dist');
const output = resolve('.local/test-results');
mkdirSync(output, {recursive:true});
const profile = mkdtempSync(join(output,'updates-'));
const server = createServer((request,response)=>{
  const file = resolve(dist,'.'+new URL(request.url,'http://localhost').pathname);
  const target = file===dist ? join(dist,'index.html') : file;
  const mime = {'.html':'text/html','.js':'application/javascript','.css':'text/css','.svg':'image/svg+xml'}[extname(target)];
  try {
    if (!mime || !target.startsWith(dist+sep)) throw Error();
    response.setHeader('Content-Type',mime);
    response.end(readFileSync(target));
  } catch {response.writeHead(404).end();}
});
let context, page;
try {
  await new Promise((done,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',done);});
  const origin='http://127.0.0.1:'+server.address().port;
  context=await chromium.launchPersistentContext(join(profile,'chrome'),{
    executablePath:process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    headless:true,viewport:{width:1152,height:780}, downloadsPath:profile,
    env:{...process.env,HOME:profile,TMPDIR:profile},
    args:['--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-breakpad','--no-default-browser-check'],
  });
  await context.route('**/*', route=>route.request().url().startsWith(origin+'/') ? route.continue() : route.abort());
  await context.addInitScript(()=>{
    const snapshot={
      schemaVersion:2,phase:3,revision:1,autonomousEnabled:false,writesEnabled:false,
      runtime:{status:'paused',paused:true,sleeping:false,activeReads:0,externalProfile:{profile:'vesivo-owned-v1',state:'ready'}},
      connection:{assetState:'verified',configState:'missing',oauthState:'disconnected',identityState:'unverified',
        scopeGranted:[],scopeMissing:[],refresh:{issued:false,status:'unconfigured'},readReady:false,sendAvailable:false},
      chats:[],readGrants:[],preferences:{appearance:'system',defaultMarker:false,automaticUpdates:sessionStorage.automatic!=='false'},
      data:{messageCount:0,bodyCount:0,operationCount:0,unknownCount:0,taskCount:0,memoryCount:0},model:null,
      agent:{enabled:false,status:'disabled',policies:[],tasks:[],memories:[],approvals:[]},
    };
    const callbacks=[],listeners={};
    const calls=window.calls=[];
    let pending;
    window.isTauri=true;
    window.__TAURI_INTERNALS__={
      transformCallback:fn=>callbacks.push(fn)-1,
      invoke:async(command,args)=>{
        if(command==='plugin:event|listen'){listeners[args.event]=callbacks[args.handler];return args.handler;}
        if(command==='plugin:event|unlisten')return;
        if(command!=='vesivo_call')throw Error('Unexpected command');
        const {requestId,method,params}=args.request;
        const reply=data=>({ok:true,revision:snapshot.revision,requestId,data});
        const error=message=>({ok:false,revision:1,requestId,error:{kind:'process',message}});
        if(method==='preferences.save') {
          sessionStorage.automatic=String(params.automaticUpdates);
          snapshot.preferences=params;
          snapshot.revision++;
        }
        if(!method.startsWith('update.'))return reply(structuredClone(snapshot));
        calls.push(args.request);
        const version='2.3.4';
        if(method==='update.check'){
          if(location.search==='?schedule' && calls.length===1)return reply({status:'current'});
          return reply({status:'available',version});
        }
        if(method==='update.cancel' && params.downloadId===pending?.id){
          pending.cancel();
          pending=null;
          return reply({status:'cancelled'});
        }
        if(params.version!==version || params.confirm!==true)throw Error('Unexpected consent');
        if(method==='update.install')return error('仍有活动正在进行，请稍后再试。');
        if(method!=='update.download')throw Error('Unexpected update');
        if(calls.some(c=>c.method==='update.cancel'))return reply({status:'verified',version});
        listeners['vesivo://update-progress']({payload:{requestId,downloaded:2,total:8}});
        return new Promise(done=>{pending={id:requestId,cancel:()=>done(error('下载已取消。'))};});
      },
    };
  });
  page=context.pages()[0];
  page.setDefaultTimeout(8000);
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  const methods=()=>page.evaluate(()=>window.calls.map(c=>c.method));
  await page.clock.install();
  // Start with no available update. The next check must be scheduled even
  // without user interaction, and only after the full two-hour interval.
  await page.goto(origin+'/?schedule');
  await page.waitForFunction(()=>window.calls.length>0);
  await page.clock.fastForward(119*60_000);
  assert.deepEqual(await methods(),['update.check']);
  await page.clock.fastForward(60_000);
  await page.locator('.vs-version-link strong',{hasText:'下载中'}).waitFor();
  assert.deepEqual(await methods(),['update.check','update.check','update.download']);

  await page.goto(origin+'/');
  await page.locator('.vs-version-link strong',{hasText:'下载中'}).waitFor();
  assert.deepEqual(await methods(),['update.check','update.download']);
  await page.locator('.vs-version-link').click();
  const dialog=page.getByRole('dialog',{name:'软件更新'});
  const button=name=>dialog.getByRole('button',{name,exact:true});
  await dialog.getByText('正在下载 · 25%').waitFor();
  await button('取消下载').click();
  await dialog.getByText('下载已取消。').waitFor();
  await button('下载 v2.3.4').click();
  await dialog.getByText('v2.3.4 已下载并通过验签').waitFor();
  assert.deepEqual(await methods(),['update.check','update.download','update.cancel','update.download']);
  await button('稍后再说').click();
  await page.emulateMedia({colorScheme:'dark'});
  await page.locator('.vs-version-link').click();
  await button('安装并重启').click();
  await dialog.getByText('仍有活动正在进行，请稍后再试。').waitFor();
  assert.equal((await methods()).at(-1),'update.install');
  await dialog.getByRole('switch',{name:'自动检查并下载更新'}).click();
  await dialog.locator('[role="switch"][aria-checked="false"]').waitFor();
  await page.reload();
  await page.locator('.vs-version-link').waitFor();
  assert.deepEqual(await methods(),[]);
  await page.clock.fastForward(120*60_000);
  assert.deepEqual(await methods(),[]);
  await page.locator('.vs-version-link').click();
  await button('下载 v2.3.4').waitFor();
  assert.deepEqual(await methods(),['update.check']);
  assert.deepEqual(errors,[]);
  console.log('Two-hour check, auto download, cancel, manual install, busy refusal, opt-out and manual check passed.');
} catch (error) {
  await page?.screenshot({path:join(output,'updates.png')}).catch(()=>{});
  throw error;
} finally {
  await context?.close();
  server.close();
  rmSync(profile,{recursive:true,force:true});
}
