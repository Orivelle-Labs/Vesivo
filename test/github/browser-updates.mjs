// Exercise the production bundle with a private Chrome profile and synthetic IPC.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve, join, extname, sep } from 'node:path';
import { chromium } from '@playwright/test';
import { resolveVersion } from '../../tools/version.mjs';
import { checkLaunch } from './browser-launch.mjs';
import { checkWindowsLaunch } from '../windows/desktop/browser-launch.mjs';

const dist = resolve(process.env.VESIVO_UI_DIST || 'dist');
// The native host and the bundled version must agree on tagged builds.
// Untagged previews use the same stable 1.x fixture as the store tests.
const currentVersion = resolveVersion().tag?.slice(1) ?? '1.2.17';
const [majorNumber, minor, patch] = currentVersion.split('.').map(Number);
const patchVersion = [majorNumber, minor, patch + 1].join('.');
const majorVersion = [majorNumber + 1, 0, 0].join('.');
const output = resolve('.local/test-results');
mkdirSync(output, {recursive:true});
const profile = mkdtempSync(join(output,'updates-'));
const server = createServer((request,response)=>{
  const file = resolve(dist,'.'+new URL(request.url,'http://localhost').pathname);
  const target = file===dist ? join(dist,'index.html') : file;
  const mime = {'.html':'text/html','.js':'application/javascript','.css':'text/css','.svg':'image/svg+xml','.webp':'image/webp'}[extname(target)];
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
    args:['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-breakpad','--no-default-browser-check'],
  });
  await context.route('**/*', route=>route.request().url().startsWith(origin+'/') ? route.continue() : route.abort());
  await context.addInitScript(({currentVersion, patchVersion, majorVersion})=>{
    const snapshot={
      schemaVersion:2,phase:3,revision:1,autonomousEnabled:false,writesEnabled:false,
      runtime:{status:'paused',paused:true,sleeping:false,activeReads:0,externalProfile:{profile:'vesivo-owned-v1',state:location.search==='?blocked'?'blocked':'ready'}},
      connection:{assetState:'verified',configState:'missing',oauthState:'disconnected',identityState:'unverified',
        scopeGranted:[],scopeMissing:[],refresh:{issued:false,status:'unconfigured'},readReady:false,sendAvailable:false},
      chats:[],readGrants:[],preferences:{appearance:'system',defaultMarker:false,automaticUpdates:sessionStorage.automatic!=='false'},
      data:{messageCount:0,bodyCount:0,operationCount:0,unknownCount:0,taskCount:0,memoryCount:0},model:null,
      agent:{enabled:false,status:'disabled',policies:[],tasks:[],memories:[],approvals:[]},
    };
    if (location.search === '?cloud') {
      Object.assign(snapshot.connection, { profile:'vesivo-owned-v1', independentStorageAccepted:true,
        identityState:'verified', readReady:true, accountAlias:'synthetic-account' });
      snapshot.agent.replySettings = {scope:'both',delivery:'auto',cloudDocuments:false};
      snapshot.model = {protocol:'openai-responses',model:'synthetic-model',ready:true,fingerprint:'fixture'};
      snapshot.preferences.automaticUpdates = false;
    }
    const callbacks=[],listeners={};
    const calls=window.calls=[];
    let pending;
    window.isTauri=location.search!=='?web';
    window.menuAction=payload=>listeners['vesivo://menubar']({payload});
    window.__TAURI_INTERNALS__={
      transformCallback:fn=>callbacks.push(fn)-1,
      invoke:async(command,args)=>{
        if(command==='plugin:event|listen'){listeners[args.event]=callbacks[args.handler];return args.handler;}
        if(command==='plugin:event|unlisten')return;
        if (location.pathname === '/menubar.html') {
          if (command !== 'menubar_action' || args.action !== 'ready') throw Error('Unexpected tray command');
          window.cardEvent = (name, payload) => listeners['vesivo://menubar-' + name]({payload});
          return;
        }
        if (command==='vesivo_transition') {
          calls.push({method:command,args});
          if (args.action==='open') throw Error('offline');
          return;
        }
        if(command!=='vesivo_call')throw Error('Unexpected command');
        const {requestId,method,params}=args.request;
        if (location.search==='?late' && method==='snapshot') {
          await new Promise(resolve=>{window.deliverSnapshot=resolve;});
          snapshot.connection.accountAlias='synthetic-account';
        }
        if (location.search==='?transition'||location.search==='?ambiguous') {
          calls.push(args.request);
          return {ok:false,revision:0,requestId,error:{kind:'unsupported',
            message:location.search==='?transition' ? '请先安装并打开 Vesivo 1.1.0，完成数据接管后再安装当前版本。' : 'Untrusted error'}};
        }
        const reply=data=>({ok:true,revision:snapshot.revision,requestId,data});
        const error=(message,kind='process')=>({ok:false,revision:1,requestId,error:{kind,message}});
        if(method==='preferences.save') {
          sessionStorage.automatic=String(params.automaticUpdates);
          snapshot.preferences=params;
          snapshot.revision++;
        }
        if(!method.startsWith('update.'))return reply(structuredClone(snapshot));
        calls.push(args.request);
        const version=location.search==='?major' ? majorVersion : patchVersion;
        if(method==='update.check'){
          if(location.origin==='http://tauri.localhost')return reply({status:'disabled'});
          if(window.upToDate || (location.search==='?schedule' && calls.length===1))return reply({status:'current'});
          if(window.checkFailure)return error(window.checkFailure.message, window.checkFailure.kind);
          if(location.search==='?major')return reply({status:'major',currentVersion,version});
          return reply({status:'available',currentVersion,version});
        }
        if(method==='update.cancel' && params.downloadId===pending?.id){
          pending.cancel();
          pending=null;
          return reply({status:'cancelled'});
        }
        if(params.version!==version || params.confirm!==true)throw Error('Unexpected consent');
        if(method==='update.openNotes')return reply({status:'major',currentVersion,version});
        if(method==='update.install')return new Promise(done=>{
          window.installProgress=(id=requestId)=>listeners['vesivo://update-progress']({payload:{requestId:id,phase:'installing'}});
          window.stopInstall=message=>done(error(message));
        });
        if(method!=='update.download')throw Error('Unexpected update');
        window.reportProgress=(downloaded,total)=>listeners['vesivo://update-progress']({payload:{requestId,downloaded,total}});
        return new Promise(done=>{
          pending={id:requestId,cancel:()=>done(error('下载已取消。'))};
          window.finishDownload=()=>{pending=null;done(reply({status:'verified',currentVersion,version}));};
        });
      },
    };
  }, {currentVersion, patchVersion, majorVersion});
  page=context.pages()[0];
  page.setDefaultTimeout(8000);
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  const methods=()=>page.evaluate(()=>window.calls.map(c=>c.method));
  const panel=page.getByRole('region',{name:'软件更新'});
  const button=name=>panel.getByRole('button',{name,exact:true});
  const shortcut=page.locator('.vs-version-link');
  const settings=page.getByRole('link',{name:'设置',exact:true});
  const badge=settings.locator('.vs-update-badge');
  async function checkBadge(label) {
    const hint=label ? label+' · v'+(label==='新主版本' ? majorVersion : patchVersion) : null;
    assert.equal(await badge.isVisible(),!!label);
    assert.equal(await settings.getAttribute('title'),hint);
    assert.equal(await settings.getAttribute('aria-description'),hint);
  }
  const overview=page.getByRole('link',{name:'概览',exact:true});
  const progress=panel.getByRole('progressbar',{name:'下载进度'});
  const meter=panel.locator('.update-meter');
  async function checkWaitingForProgress() {
    await progress.locator('.indeterminate').waitFor();
    assert.equal(await progress.getAttribute('aria-valuenow'),null);
    assert.equal(await meter.innerText(),'');
    assert.equal(await button('取消下载').isEnabled(),true);
  }
  await page.clock.install();
  await checkLaunch(page,origin);
  // A major release is guidance only. The real background timer may refresh
  // that offer, but it must neither open a page nor touch the package path.
  await page.goto(origin+'/?major');
  await shortcut.getByText('新主版本').waitFor();
  await checkBadge('新主版本');
  await shortcut.click();
  const major = panel.getByText(`发现新主版本 v${majorVersion}，不会自动下载或安装。`);
  await major.waitFor();
  assert.equal(await button('下载更新').count(),0);
  assert.equal(await button('安装并重启').count(),0);
  assert.equal(await page.getByRole('dialog').count(),0);
  assert.deepEqual(await methods(),['update.check']);
  const notes = page.getByRole('dialog',{name:`查看 v${majorVersion} 的升级说明？`});
  await button('查看升级说明').click();
  await notes.getByText(/GitHub 官方发布页/).waitFor();
  await page.keyboard.press('Escape');
  await notes.waitFor({state:'hidden'});
  assert.deepEqual(await methods(),['update.check']);
  await button('查看升级说明').click();
  await notes.getByRole('button',{name:'取消'}).click();
  await notes.waitFor({state:'hidden'});
  assert.deepEqual(await methods(),['update.check']);
  await button('查看升级说明').click();
  await notes.waitFor();
  await page.clock.fastForward(120*60_000);
  await notes.waitFor({state:'hidden'});
  await major.waitFor();
  assert.deepEqual(await methods(),['update.check','update.check']);
  await button('查看升级说明').click();
  const confirmNotes = notes.getByRole('button',{name:'打开官方说明'});
  await confirmNotes.focus();
  await page.keyboard.press('Enter');
  await notes.waitFor({state:'hidden'});
  await major.waitFor();
  assert.deepEqual(await methods(),['update.check','update.check','update.openNotes']);
  assert.deepEqual(await page.evaluate(()=>window.calls.at(-1).params),{version:majorVersion,confirm:true});
  for (const [kind,message] of [['unsupported','缺少升级所需的中间版本，无法跳过。请稍后重新检查。'],['network','无法连接更新服务，请稍后重试。']]) {
    await page.evaluate(value=>{window.checkFailure=value;},{kind,message});
    await page.clock.fastForward(120*60_000);
    await panel.getByText(message).waitFor();
    await checkBadge(null);
    assert.equal(await button('查看升级说明').count(),0);
    assert.equal(await button('检查更新').count(),1);
  }
  assert.deepEqual(await methods(),['update.check','update.check','update.openNotes','update.check','update.check']);
  console.log('Major release notes require confirmation, stale offers expire, and missing steps differ from network errors.');
  // Viewing Settings must neither trigger another request nor suppress the next scheduled check.
  await page.goto(origin+'/?schedule');
  await page.waitForFunction(()=>window.calls.length>0);
  await shortcut.click();
  await panel.getByText('已是最新版本').waitFor();
  await checkBadge(null);
  assert.equal(new URL(page.url()).hash,'#/settings');
  assert.equal(await page.evaluate(()=>document.activeElement.id),'software-updates');
  assert.equal(await page.getByRole('dialog').count(),0);
  const header=page.locator('.vs-settings .head');
  assert.equal(await header.locator('button').count(),1);
  assert.equal(await header.getByRole('button',{name:'诊断日志',exact:true}).isVisible(),true);
  assert.equal(await page.getByRole('button',{name:'检查更新',exact:true}).count(),1);
  assert.equal(await button('检查更新').count(),1);
  await page.clock.fastForward(119*60_000);
  assert.deepEqual(await methods(),['update.check']);
  await page.clock.fastForward(60_000);
  await panel.getByText(`正在下载 v${patchVersion}`).waitFor();
  await checkBadge('下载中');
  assert.deepEqual(await methods(),['update.check','update.check','update.download']);
  await checkWaitingForProgress();
  await page.evaluate(()=>window.reportProgress(8,8));
  await panel.getByText(`正在验证 v${patchVersion}…`).waitFor();
  assert.equal(await button('取消下载').isDisabled(),true);
  assert.equal(await button('安装并重启').count(),0);

  await page.goto(origin+'/');
  await shortcut.getByText('下载中').waitFor();
  await checkBadge('下载中');
  const dot=await badge.boundingBox();
  const taskCount=await page.getByRole('link',{name:/任务/}).locator('.vs-nav-count').boundingBox();
  const row=await settings.boundingBox();
  assert.equal(dot.x+dot.width/2,taskCount.x+taskCount.width/2);
  assert.equal(dot.y+dot.height/2,row.y+row.height/2);
  assert.deepEqual(await methods(),['update.check','update.download']);
  await settings.click();
  await page.evaluate(()=>window.reportProgress(2,8));
  await panel.getByText('25%').waitFor();
  assert.equal(await shortcut.locator('strong').count(),0);
  assert.equal(await progress.getAttribute('aria-valuenow'),'25');
  assert.doesNotMatch(await panel.innerText(),/GitHub|发布页|验签|安装前/);
  await overview.click();
  await shortcut.getByText('下载中').waitFor();
  await shortcut.click();
  await panel.getByText('25%').waitFor();
  assert.deepEqual(await methods(),['update.check','update.download']);
  await page.evaluate(()=>window.reportProgress(1572864,null));
  await panel.getByText('1.5 MB').waitFor();
  assert.equal(await progress.getAttribute('aria-valuenow'),null);
  await button('取消下载').click();
  await panel.getByText(`发现新版本 v${patchVersion}`).waitFor();
  await checkBadge('有新版本');
  assert.equal(await progress.count(),0);
  await button('下载更新').click();
  await checkWaitingForProgress();
  for (const [bytes,label] of [[0,''],[8,'8 B'],[4096,'4 KB'],[1572864,'1.5 MB']]) {
    await page.evaluate(n=>window.reportProgress(n,null),bytes);
    assert.equal(await meter.innerText(),label);
  }
  await page.evaluate(()=>window.reportProgress(1572864,1572864));
  assert.equal(await meter.innerText(),'100%');
  await panel.getByText(`正在验证 v${patchVersion}…`).waitFor();
  await page.evaluate(()=>window.finishDownload());
  await panel.getByText(`v${patchVersion} 已就绪`).waitFor();
  assert.deepEqual(await methods(),['update.check','update.download','update.cancel','update.download']);
  await overview.click();
  await shortcut.getByText('可安装').waitFor();
  await page.emulateMedia({colorScheme:'dark'});
  await checkBadge('可安装');
  await shortcut.click();
  await panel.getByText(`v${patchVersion} 已就绪`).waitFor();
  assert.doesNotMatch(await panel.innerText(),/GitHub|安装前|备份|验签|稍后再说/);
  assert.equal(await panel.getByRole('button').count(),1);
  await button('安装并重启').click();
  await panel.getByText('正在等待当前活动结束，随后自动安装…').waitFor();
  assert.equal(await button('等待中').isDisabled(),true);
  assert.equal(await panel.getByRole('switch').isDisabled(),true);
  await page.evaluate(()=>window.installProgress('stale'));
  await checkBadge('等待中');
  await page.evaluate(()=>window.stopInstall('请先完成或取消飞书连接和授权，再安装更新。'));
  await panel.getByText(`v${patchVersion} · 请先完成或取消飞书连接和授权，再安装更新。`).waitFor();
  assert.equal(await panel.getByRole('switch').isEnabled(),true);
  await button('安装并重启').click();
  await button('等待中').waitFor();
  await page.evaluate(()=>window.installProgress());
  await panel.getByText(`正在安装 v${patchVersion}…`).waitFor();
  assert.equal(await button('安装中').isDisabled(),true);
  await checkBadge('安装中');
  await page.evaluate(()=>window.stopInstall('无法安全保存更新，请检查磁盘空间和应用目录权限。'));
  await panel.getByText(`v${patchVersion} · 无法安全保存更新，请检查磁盘空间和应用目录权限。`).waitFor();
  await checkBadge('可安装');
  assert.equal((await methods()).filter(m=>m==='update.install').length,2);
  assert.equal((await methods()).filter(m=>m==='update.download').length,2);
  assert.equal((await methods()).at(-1),'update.install');
  assert.equal(await button('安装并重启').isEnabled(),true);
  await button('重新检查').click();
  await panel.getByText(`发现新版本 v${patchVersion}`).waitFor();
  assert.equal((await methods()).at(-1),'update.check');
  await page.evaluate(()=>{window.upToDate=true;});
  await page.clock.fastForward(120*60_000);
  await panel.getByText('已是最新版本').waitFor();
  await checkBadge(null);
  await panel.getByRole('switch',{name:'自动检查并下载'}).click();
  await panel.locator('[role="switch"][aria-checked="false"]').waitFor();
  await page.reload();
  await panel.getByText('尚未检查更新').waitFor();
  await checkBadge(null);
  assert.deepEqual(await methods(),[]);
  await page.clock.fastForward(120*60_000);
  await shortcut.click();
  assert.deepEqual(await methods(),[]);
  await button('检查更新').click();
  await button('下载更新').waitFor();
  await checkBadge('有新版本');
  assert.deepEqual(await methods(),['update.check']);
  await page.goto(origin+'/?ambiguous');
  await page.getByRole('alert').getByText('暂不支持此操作。').waitFor();
  assert.equal(await page.locator('.vs-launch-mark').count(),0);
  assert.equal(await page.locator('.vs-transition').count(),0);
  await page.goto(origin+'/?transition');
  await page.getByRole('heading',{name:'请先安装并打开 Vesivo 1.1.0'}).waitFor();
  assert.equal(await page.locator('.vs-launch-mark').count(),0);
  const transition=page.locator('.vs-transition');
  assert.match(await transition.innerText(),/再安装当前版本 Vesivo .+。/);
  assert.match(await transition.innerText(),/离线安装/);
  assert.equal(await page.getByRole('navigation').count(),0);
  assert.equal(await page.getByRole('button').count(),2);
  await page.clock.fastForward(120*60_000);
  assert.deepEqual(await methods(),['snapshot']);
  await page.getByRole('button',{name:'打开 1.1.0 发行页'}).click();
  await page.getByRole('alert').getByText(/已下载的 Vesivo 1.1.0 安装包/).waitFor();
  await page.getByRole('button',{name:'退出 Vesivo'}).click();
  assert.deepEqual(await page.evaluate(()=>window.calls.slice(1)),[
    {method:'vesivo_transition',args:{action:'open'}},
    {method:'vesivo_transition',args:{action:'quit'}}
  ]);
  await checkWindowsLaunch(page,origin);
  for (const host of [origin, 'http://tauri.localhost']) {
    await page.goto(host+'/?cloud');
    await page.getByTitle('自主代理设置').click();
    const dialog = page.getByRole('dialog', { name: '自主代理' });
    const option = dialog.getByRole('switch', { name:'自动阅读云文档',exact:true });
    const help = dialog.locator('#cloud-help');
    const text = '开启后，青雀会从符合条件的新消息中识别飞书云文档链接，按权限读取内容并进行分析。';
    assert.equal(await option.isChecked(), false);
    assert.equal(await option.getAttribute('aria-describedby'), 'cloud-help');
    assert.equal(await help.innerText(), text);
    await dialog.getByText('自动阅读云文档',{exact:true}).click();
    assert.equal(await option.isChecked(), true);
    assert.equal(await help.innerText(), text+'涉及这些文档的回复仍需你确认。');
    await dialog.getByRole('button',{name:'取消'}).click();
    await dialog.waitFor({state:'hidden'});
    await page.getByTitle('自主代理设置').click();
    assert.equal(await option.isChecked(), false);
    await dialog.getByRole('button',{name:'取消'}).click();
  }
  console.log('Cloud document scope, permissions and reply confirmation passed on both desktop surfaces.');
  assert.deepEqual(errors,[]);
  console.log('Settings navigation, two-hour check, download progress, cancel, waiting for idle, install failure and retry, opt-out manual check and offline transition prompt passed.');
} catch (error) {
  await page?.screenshot({path:join(output,'updates.png')}).catch(()=>{});
  throw error;
} finally {
  await context?.close();
  server.close();
  rmSync(profile,{recursive:true,force:true});
}
