/** Production frontend with synthetic IPC only; never a native/signing/account acceptance. */
import {resolveVersion} from '../../../tools/version.mjs';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve, join, extname, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const dist = join(root, 'dist');
const scratch = join(root, '.local/phase4-test');
const out = process.argv.includes('--local') ? join(scratch,'settings-check') : join(root, 'evidence/phase4/ui');
mkdirSync(scratch, { recursive: true, mode: 0o700 });
mkdirSync(join(out, 'screenshots'), { recursive: true });
const profile = mkdtempSync(join(scratch, 'browser-'));
mkdirSync(join(profile, 'tmp'), { mode: 0o700 });
const release = resolveVersion(root);
const hashFile = path => createHash('sha256').update(readFileSync(join(root, path))).digest('hex');
const server = createServer((request, response) => {
  const path = resolve(dist, '.' + new URL(request.url, 'http://localhost').pathname);
  if (!path.startsWith(dist + sep) && path !== dist) { response.writeHead(403); response.end(); return; }
  try {
    const target = path === dist ? join(dist, 'index.html') : path;
    response.setHeader('Content-Type', ({ '.html': 'text/html', '.js': 'application/javascript', '.css': 'text/css', '.svg':'image/svg+xml', '.webp':'image/webp' })[extname(target)] ?? 'application/octet-stream');
    response.end(readFileSync(target));
  } catch { response.writeHead(404); response.end(); }
});
let browser;
const screenshots = [];
try {
  await new Promise((done, reject) => { server.once('error', reject); server.listen(0, '127.0.0.1', done); });
  const origin = `http://127.0.0.1:${server.address().port}`;
  browser = await chromium.launchPersistentContext(join(profile, 'profile'), {
    executablePath: process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    headless: true, viewport: { width: 1248, height: 900 }, colorScheme: 'light',
    downloadsPath: join(profile, 'downloads'),
    env: { ...process.env, TMPDIR: join(profile, 'tmp') },
    args: ['--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions', '--disable-breakpad', '--no-default-browser-check'],
  });
  await browser.route('**/*', route => route.request().url().startsWith(origin + '/') ? route.continue() : route.abort());
  await browser.addInitScript(() => {
    const snapshot = {
      schemaVersion: 2, phase: 3, revision: 1, autonomousEnabled: false, writesEnabled: false,
      runtime: { status: 'paused', paused: true, sleeping: false, activeReads: 0, nodeVersion: 'v24.18.0', cliVersion: '1.0.100', externalProfile: { profile: 'vesivo-owned-v1', state: 'ready' } },
      connection: { assetState: 'verified', configState: 'missing', oauthState: 'disconnected', identityState: 'unverified', sessionId: null, attemptId: null, displayName: null, accountAlias: null, scopeGranted: [], scopeMissing: [], refresh: { issued: false, expiresAt: null, status: 'unconfigured' }, readReady: false, sendAvailable: false, reason: null, canOpenBrowser: false, sharedStorageAccepted: false, profile: 'vesivo-owned-v1', independentStorageAccepted: false },
      chats: [], readGrants: [], preferences: { appearance: 'system', defaultMarker: false },
      data: { messageCount: 1286, bodyCount: 1204, operationCount: 36, unknownCount: 0, taskCount: 0, memoryCount: 0 }, model: null,
      agent: { enabled: false, status: 'disabled', modelFingerprint: null, policies: [], tasks: [], memories: [], approvals: [] },
    };
    globalThis.isTauri = true;
    globalThis.__vesivoFixtureCalls = [];
    const callbacks=[], listeners={};
    globalThis.__menuActions=[];
    globalThis.__dispatch=(event,payload)=>listeners[event]({payload});
    globalThis.setAsset = assetState => {
      snapshot.connection.assetState = assetState;
      snapshot.revision++;
      listeners['vesivo://state']({payload: structuredClone(snapshot)});
    };
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback: fn => callbacks.push(fn)-1,
      invoke: async (command, args) => {
        if (command === 'plugin:event|listen') { listeners[args.event]=callbacks[args.handler];return args.handler; }
        if (command === 'plugin:event|unlisten') return;
        if (command === 'menubar_publish') { globalThis.__summary=args.summary; return; }
        if (command === 'menubar_action') { globalThis.__menuActions.push(args.action); return; }
        if (command !== 'vesivo_call') throw Error('Synthetic IPC command refused');
        globalThis.__vesivoFixtureCalls.push(args.request);
        const {requestId, params, method} = args.request;
        const result=data=>({requestId,revision:snapshot.revision,ok:true,data});
        if (method==='update.check') return result({status:'disabled'});
        if (method==='preferences.save') {
          if (globalThis.__rejectPreferences) return {requestId, revision:snapshot.revision, ok:false, error:{kind:'validation',message:'synthetic'}};
          Object.assign(snapshot.preferences,params);
          snapshot.revision++;
        }
        if (method.startsWith('model.login.')) {
          const status=method==='model.login.cancel'?'canceled':method==='model.login.status'?'complete':'waiting';
          return result({attemptId:'test-signin',status,canOpen:status==='waiting',expiresAtMs:Date.now()+60_000,reason:null});
        }
        const names={"gpt-6-luna":"GPT-6 Luna","gpt-6":"GPT-6","gpt-5.4":"GPT-5.4","gpt-5.4-mini":"GPT-5.4 Mini","gpt-5.3-codex":"GPT-5.3 Codex","gpt-5.2":"GPT-5.2","other":"Other"};
        if (method==='model.save' || method==='model.saveChatGPT') {
          const plan=method==='model.saveChatGPT';
          snapshot.model={protocol:plan?'chatgpt':params.protocol,endpoint:params.endpoint??'',ready:true,model:params.model,models:params.models,
            displayNames:Object.fromEntries([params.model,...Object.values(params.models)].map(id=>[id,names[id]])),
            fingerprint:'a'.repeat(63)+(snapshot.revision%10),keyConfigured:true,keyHint:null};
          snapshot.revision++;
        }
        if (method==='model.list') {
          if (params.modelFingerprint && params.endpoint) return {
            requestId,revision:snapshot.revision,ok:false,error:{kind:'auth',message:'无法读取本机密钥，请重新输入 API Key 并保存。'},
          };
          if (params.modelFingerprint) await new Promise(resolve=>{globalThis.__finishList=resolve});
          const models=Object.entries(names).map(([id,name])=>({id,name}));
          return result({manual:false,models,...(params.attemptId || !params.endpoint ? {catalogId:'fixture-catalog'} : {})});
        }
        if (args.request.method === 'connection.prepare' && args.request.params.acceptIndependentStorage === true) {
          snapshot.connection.independentStorageAccepted = true;
          snapshot.revision++;
        }
        if (args.request.method === 'connection.start') {
          Object.assign(snapshot.connection, { configState:'preparing',oauthState:'waiting_browser',sessionId:'synthetic',canOpenBrowser:true });
          snapshot.revision++;
        }
        return { requestId: args.request.requestId, revision: snapshot.revision, ok: true, data: structuredClone(snapshot) };
      },
    };
  });
  const page = browser.pages()[0];
  page.setDefaultTimeout(6000);
  const pageErrors = [];
  page.on('pageerror', error => pageErrors.push(error.message));
  const capture = async name => {
    const path = join(out, 'screenshots', name + '.png');
    await page.mouse.move(0,0);await page.screenshot({ path,animations:'disabled' });
    screenshots.push({ path: 'evidence/phase4/ui/screenshots/' + name + '.png', sha256: createHash('sha256').update(readFileSync(path)).digest('hex') });
  };
  const startup = [{method:'snapshot',params:{}},{method:'update.check',params:{}}];
  const calls = () => page.evaluate(() => globalThis.__vesivoFixtureCalls.map(({method,params})=>({method,params})));
  const methods = async () => (await calls()).map(c=>c.method);
  await page.goto(origin + '/');
  await page.getByRole('button', { name: '开始连接' }).waitFor();
  // The live controls mount beneath the intro before the overview is visible.
  await page.locator('.vs-launch-mark').waitFor({ state: 'detached' });
  assert.equal(await page.locator('.vs-window').getAttribute('inert'), null);
  assert.deepEqual(await calls(), startup);
  const layout = await page.evaluate(() => ({
    sidebar: document.querySelector('.vs-sidebar').getBoundingClientRect().width,
    toolbar: document.querySelector('.vs-toolbar')?.getBoundingClientRect().height ?? 0,
    navigation: document.querySelectorAll('.vs-sidebar a.vs-nav-item').length,
    accent: getComputedStyle(document.querySelector('#vesivo-ui')).getPropertyValue('--vs-accent').trim(),
  }));
  assert.equal(await page.locator('.vs-version').innerText(),release.label);
  assert.deepEqual(layout, { sidebar: 176, toolbar: 0, navigation: 5, accent: '#375a7d' });
  {
    assert.equal(await page.getByText('点击「继续活动」恢复运行。').count(), 0, 'do not suggest resuming before Feishu is ready');
    assert.equal(await page.locator('.vs-empty-state p').count(), 0, 'an empty overview needs no explanatory paragraphs');
    await page.locator('.vo .scene').evaluate(async el=>{
      const image = new Image();
      image.src = getComputedStyle(el).backgroundImage.split('"')[1];
      await image.decode();
    });
    await capture('overview-light');
    await page.getByRole('button', { name: '开始连接' }).click();
    const connection = page.getByRole('dialog');
    const prepare = connection.getByRole('button', { name: '前往飞书授权' });
    assert.equal(await connection.getByRole('checkbox').count(),0);
    assert.match(await connection.innerText(),/继续即同意在本机独立保存飞书登录凭据/);
    const asset=async state=>{
      await page.evaluate(s => globalThis.setAsset(s),state);
      await prepare.evaluate(async el=>{getComputedStyle(el).color;await Promise.all(el.getAnimations().map(a=>a.finished));});
    };
    const colors = () => prepare.evaluate(button => {
      const { backgroundColor, color, opacity } = getComputedStyle(button);
      return { backgroundColor, color, opacity };
    });
    await prepare.waitFor();
    for (const theme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction(value => document.documentElement.dataset.vsTheme === value, theme);
      await page.mouse.move(0, 0);
      await asset('blocked');
      assert.equal(await prepare.isDisabled(), true);
      const disabled = await colors();
      assert.notEqual(disabled.backgroundColor, await connection.evaluate(dialog => getComputedStyle(dialog).backgroundColor));
      assert.notEqual(disabled.backgroundColor, 'rgba(0, 0, 0, 0)');
      await prepare.hover();
      assert.deepEqual(await colors(), disabled, theme + ' disabled button must retain its colors on hover');
      await page.mouse.move(0,0); await asset('verified');
      assert.equal(await prepare.isEnabled(), true);
      const enabled = await colors();
      assert.notEqual(enabled.backgroundColor,disabled.backgroundColor); assert.equal(Number(enabled.opacity),1);
      await prepare.hover();
      await prepare.evaluate(async el=>{await Promise.all(el.getAnimations().map(a=>a.finished));});
      assert.notEqual((await colors()).backgroundColor, enabled.backgroundColor);
      await asset('blocked');
      assert.equal(await prepare.isDisabled(), true);
    }
    await page.emulateMedia({ colorScheme: 'light' });
    await page.waitForFunction(() => document.documentElement.dataset.vsTheme === 'light');
    assert.doesNotMatch(await connection.textContent(), /存储与权限|授权窗口诊断|查看本机诊断/);
    assert.deepEqual(await calls(), startup);
    await asset('verified');
    assert.match(await prepare.getAttribute('class'), /primary/);
    assert.equal((await connection.boundingBox()).width,452);
    await capture('connection-consent-light');
    await prepare.click();
    await connection.getByRole('button',{name:'重新打开授权窗口'}).waitFor();
    assert.doesNotMatch(await connection.textContent(), /授权窗口诊断|查看本机诊断/);
    assert.equal(await connection.locator('.wait .horizon').count(),1);
    await capture('connection-light');
    assert.deepEqual(await calls(), [...startup, { method: 'connection.prepare', params: { acceptIndependentStorage: true } }, { method: 'connection.start', params: { mode: 'create' } }, {method:'connection.openBrowser',params:{}}]);
    await page.getByRole('button', { name: '关闭', exact: true }).click();
    await page.getByRole('link', { name: '设置', exact: true }).click();
  }
  await page.getByRole('heading',{name:'数据',exact:true}).waitFor();
  const settings = page.locator('.vs-settings');
  assert.doesNotMatch(await settings.innerText(),/平台连接|使用与恢复|关于 Vesivo|后台运行|退出 Vesivo|默认预算/);
  const updates = settings.getByRole('region',{name:'软件更新'});
  await updates.getByText('请使用 DMG 手动升级').waitFor();
  assert.equal(await updates.locator('button').count(),0);
  assert.equal(await page.locator('.vs-content aside').count(),0);
  const geometry=await settings.evaluate(el=>({width:el.clientWidth,scrollWidth:el.scrollWidth}));
  assert.ok(geometry.scrollWidth<=geometry.width+1);
  await capture('settings-light');
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.waitForFunction(() => document.documentElement.dataset.vsTheme === 'dark');
  assert.equal(await page.locator('#vesivo-ui').evaluate(element => getComputedStyle(element).getPropertyValue('--vs-accent').trim()), '#97a9bb');
  await capture('settings-dark');
  await page.emulateMedia({colorScheme:'light'});
  const byButton = (name,scope=page)=>scope.getByRole('button',{name,exact:true});
  const dialog=page.getByRole('dialog');
  const checkEditorExit = async close => {
    const before = await dialog.evaluate(el => {
      // offsetHeight ignores the transform used by the dialog's own exit animation.
      const form = () => ({height:el.offsetHeight, text:el.querySelector('form').innerText});
      globalThis.__editorExit = [];
      el.addEventListener('animationstart', event => {
        if (event.target !== el || el.dataset.state !== 'closed') return;
        globalThis.__editorExit.push({...form(), hasKey:!!el.querySelector('#model-key')?.value});
      });
      return form();
    });
    await close();
    await dialog.waitFor({state:'detached'});
    assert.deepEqual(await page.evaluate(()=>globalThis.__editorExit),[{...before,hasKey:false}],
      'the closing editor must keep the visible step and height while restoring the settings page');
  };
  assert.equal(await page.locator('#model-endpoint').count(),0);
  await byButton('连接模型').click();
  await byButton('ChatGPT',dialog).click();
  await byButton('登录 ChatGPT',dialog).waitFor();
  assert.equal(await dialog.getByRole('combobox').count(),0);
  await capture('settings-chatgpt');
  await byButton('API',dialog).click();
  assert.equal(await dialog.getByLabel('API 地址', { exact:true }).count(),1);
  assert.equal(await dialog.getByLabel('API Key', { exact:true }).count(),1);
  assert.equal(await dialog.getByRole('combobox').count(),0);
  assert.doesNotMatch(await dialog.innerText(),/接口协议|服务地址/);
  await page.locator('#model-endpoint').fill('https://fixture.invalid/v1');
  await page.locator('#model-key').fill('synthetic');
  const model=page.getByRole('combobox',{name:'定期学习'});
  assert.equal(await model.count(),0);
  assert.equal(await page.evaluate(()=>globalThis.__vesivoFixtureCalls.some(x=>x.method.startsWith('model.'))),false);
  await capture('settings-api');
  await page.getByRole('button',{name:'测试连接'}).click();
  await byButton('保存连接',dialog).waitFor();
  assert.ok(await byButton('保存连接',dialog).isDisabled());
  await capture('settings-tested');
  await model.click();
  const search=page.getByRole('textbox',{name:'搜索模型'});
  await search.fill('gpt');
  const options=page.getByRole('option');
  assert.equal(await options.count(),6);
  await search.press('Enter');
  assert.equal(await model.innerText(),'GPT-6 Luna');
  await model.click();await search.fill('gpt');
  const list=page.getByRole('listbox');
  await list.getByRole('option',{selected:true}).waitFor();
  assert.equal(await list.getByRole('option',{selected:true}).innerText(),'GPT-6 Luna');
  const popup=await page.locator('.vs-choice-popup').boundingBox();
  assert.ok(popup.y>=0&&popup.y+popup.height<=900);
  const icon=await page.locator('.vs-choice-popup .finder svg').boundingBox();
  const input=await search.boundingBox();
  assert.ok(icon.x+icon.width<input.x&&Math.abs(icon.y+icon.height/2-input.y-input.height/2)<1);
  assert.doesNotMatch(await list.innerText(),/gpt-/);
  assert.equal(await list.getByRole('option').first().getAttribute('title'),'GPT-6 Luna');
  await capture('model-menu');
  await search.press('ArrowDown');await search.press('Enter');
  assert.equal(await model.innerText(),'GPT-6');
  await model.click();await search.fill('absent');
  assert.equal(await options.count(),0);await search.press('Escape');
  assert.ok(!await list.isVisible());
  assert.equal(await model.innerText(),'GPT-6');
  assert.equal(await page.locator('select').count(),0);
  const throughList = [...startup.map(c=>c.method),'connection.prepare','connection.start','connection.openBrowser','connection.cancel','model.list'];
  assert.deepEqual(await methods(), throughList);
  const pick = async (scope,label,choice) => {
    await scope.getByRole('combobox',{name:label,exact:true}).click();
    await page.getByRole('option',{name:choice,exact:true}).click();
  };
  await pick(dialog,'默认模型','GPT-5.4');
  await pick(dialog,'回复起草','GPT-5.4 Mini');
  await pick(dialog,'定期学习','GPT-5.3 Codex');
  await byButton('保存连接',dialog).click();
  await dialog.waitFor({state:'hidden'});
  const throughSave = [...throughList,'model.save','snapshot'];
  assert.deepEqual(await methods(),throughSave);
  await page.locator('.vs-notice-banner button').click();
  assert.equal(await page.locator('.vs-toolbar').count(),0);
  assert.equal(await settings.getByRole('combobox').count(),7);
  const closeChoice=settings.getByRole('combobox',{name:'关闭窗口时',exact:true});
  assert.equal(await closeChoice.innerText(),'收起到菜单栏');
  assert.equal(await settings.getByText('7 个可用模型').count(),1);
  assert.equal(await settings.locator('.layers').evaluate(el=>el.naturalWidth>0),true);
  await capture('settings-configured');
  await page.setViewportSize({width:960,height:700});
  await page.emulateMedia({colorScheme:'dark'});
  await page.waitForFunction(()=>document.documentElement.dataset.vsTheme==='dark');
  await capture('settings-compact');
  assert.ok(await closeChoice.locator('span').evaluate(e=>e.scrollWidth<=e.clientWidth), 'close preference must be fully visible');
  const overflow=await settings.evaluate(el=>[el,...el.querySelectorAll('.hero,.row,.pref,.number,.choose,.name,.vs-updates,.update-detail')].map(node=>({
    element:node.className, width:node.scrollWidth-node.clientWidth,
    bottom:node.getBoundingClientRect().bottom-document.querySelector('.vs-statusbar').getBoundingClientRect().top
  })).filter(row=>row.width>1 || row.bottom>0));
  assert.deepEqual(overflow,[]);
  await page.setViewportSize({width:1248,height:900});
  await page.emulateMedia({colorScheme:'light'});
  await pick(settings,'回复起草','沿用默认模型');
  await byButton('取消',settings).click();
  assert.equal(await settings.locator('#saved-reply').innerText(),'GPT-5.4 Mini');
  await pick(settings,'任务处理','GPT-5.2');
  await byButton('编辑连接').click();
  assert.equal(await dialog.locator('#model-key').inputValue(),'');
  assert.equal(await dialog.getByRole('combobox',{name:'默认模型'}).count(),0);
  // Compare the key warning against the fully opened dialog.
  await dialog.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)));
  const apiGeometry = () => dialog.evaluate(el => [el,el.querySelector('#model-key'),el.querySelector('.actions')].map(node => {
    const {top,height}=node.getBoundingClientRect();
    return {top,height};
  }));
  const beforeError = await apiGeometry();
  await byButton('测试连接',dialog).click();
  const keyError=dialog.getByRole('alert').filter({hasText:'无法读取本机密钥，请重新输入 API Key 并保存。'});
  await keyError.waitFor();
  assert.deepEqual(await apiGeometry(),beforeError,'showing the key error must keep the dialog and controls in place');
  await dialog.locator('#model-key').fill('unsaved');
  await keyError.waitFor({state:'hidden'});
  assert.deepEqual(await apiGeometry(),beforeError,'clearing the key error must preserve the layout');
  await checkEditorExit(()=>byButton('取消',dialog).click());
  await byButton('编辑连接').click();
  assert.equal(await dialog.locator('#model-key').inputValue(),'');
  await byButton('ChatGPT',dialog).click();
  await checkEditorExit(()=>page.keyboard.press('Escape'));
  await byButton('编辑连接').click();
  await checkEditorExit(()=>byButton('关闭',dialog).click());
  await byButton('编辑连接').click();
  await checkEditorExit(()=>page.locator('.vs-reka-overlay').click({position:{x:12,y:12}}));
  await page.emulateMedia({reducedMotion:'reduce'});
  await byButton('编辑连接').click();
  await byButton('取消',dialog).click();
  await dialog.waitFor({state:'detached'});
  await page.emulateMedia({reducedMotion:'no-preference'});
  assert.equal(await settings.locator('#saved-task').innerText(),'GPT-5.2');
  await byButton('保存修改').click();
  await byButton('保存修改').waitFor({state:'hidden'});
  const saved=await page.evaluate(()=>globalThis.__vesivoFixtureCalls.filter(c=>c.method==='model.save').map(c=>c.params));
  assert.deepEqual(saved,[
    {endpoint:'https://fixture.invalid/v1',protocol:'openai-responses',apiKey:'synthetic',model:'gpt-5.4',models:{reply:'gpt-5.4-mini',learning:'gpt-5.3-codex'}},
    {endpoint:'https://fixture.invalid/v1',protocol:'openai-responses',model:'gpt-5.4',models:{reply:'gpt-5.4-mini',learning:'gpt-5.3-codex',task:'gpt-5.2'}},
  ]);
  await byButton('更多操作').click();
  await page.getByRole('menuitem',{name:'发送测试文本'}).waitFor();
  assert.deepEqual(await page.getByRole('menuitem').allTextContents(),['发送测试文本','删除模型配置']);
  await page.getByRole('menuitem',{name:'发送测试文本'}).click();
  assert.ok(await byButton('发送测试',dialog).isDisabled());
  await byButton('取消',dialog).click();
  await byButton('管理数据').click();
  assert.match(await dialog.innerText(), /本机聊天记录保留 7 天.*未完成任务.*处理结束后自动清理/s);
  await capture('settings-management');
  for (const action of ['删除正文','清除配置','彻底清除']) {
    await byButton(action,dialog).click();
    if (action==='删除正文') assert.match(await dialog.innerText(), /保留收信统计、去重和核对记录/);
    assert.equal(await byButton('确认执行',dialog).isDisabled(),action==='彻底清除');
    if(action==='彻底清除'){
      await dialog.getByRole('checkbox').check();
      assert.ok(await byButton('确认执行',dialog).isEnabled());
    }
    await byButton('取消',dialog).click();
  }
  await byButton('关闭',dialog).click();
  await byButton('编辑连接').click();
  await byButton('ChatGPT',dialog).click();
  await byButton('登录 ChatGPT',dialog).click();
  await byButton('重新打开浏览器',dialog).waitFor();
  await byButton('保存连接',dialog).waitFor();
  await pick(dialog,'默认模型','GPT-5.4');
  await checkEditorExit(()=>byButton('保存连接',dialog).click());
  assert.match(await settings.locator('.hero p').innerText(),/ChatGPT/);
  assert.deepEqual(await page.evaluate(()=>globalThis.__vesivoFixtureCalls.find(c=>c.method==='model.saveChatGPT').params),
    {catalogId:'fixture-catalog',model:'gpt-5.4',models:{}});
  assert.deepEqual(await methods(),[...throughSave,'model.list','model.save','snapshot','model.login.start','model.login.open','model.login.status','model.list','model.saveChatGPT','model.login.cancel','snapshot']);
  const defaultModel=settings.locator('#saved-name');
  assert.equal(await defaultModel.innerText(),'GPT-5.4');
  await defaultModel.click();
  await page.locator('.vs-choice .wait').waitFor();
  assert.equal(await defaultModel.innerText(),'GPT-5.4');
  assert.equal(await search.count(),0);
  assert.ok(await page.locator('.choices').evaluate(e=>e.clientHeight>=64&&e.scrollHeight===e.clientHeight));
  await capture('model-loading');
  await page.evaluate(()=>globalThis.__finishList());
  await search.waitFor();
  assert.equal(await list.getByRole('option',{selected:true}).innerText(),'GPT-5.4');
  await search.press('Escape');
  if (process.argv.includes('--local')) {
    await pick(settings,'关闭窗口时','退出 Vesivo');
    assert.equal(await closeChoice.innerText(),'退出 Vesivo');
    assert.deepEqual((await calls()).at(-1),{method:'preferences.save',params:{appearance:'system',defaultMarker:false,closeBehavior:'quit'}});
    await pick(settings,'关闭窗口时','收起到菜单栏');
    assert.equal((await calls()).at(-1).params.closeBehavior,'keep_running');
    await page.evaluate(()=>{globalThis.__rejectPreferences=true;});
    await pick(settings,'关闭窗口时','退出 Vesivo');
    await page.getByText('请检查输入和配置。',{exact:true}).waitFor();
    await page.getByRole('link',{name:'概览'}).click();
    await page.waitForURL('**/#/overview');
    assert.equal(await page.locator('.vs-error-banner').count(),0);
    await checkMenubar(browser, page, origin, out, pageErrors);
  }
  assert.deepEqual(pageErrors, []);
  const report = { schemaVersion: 1, evidenceType: 'offline_browser', scope: 'first_use_and_settings', passed: true, recordedAt: new Date().toISOString(), productVersion: release.version, buildNumber: release.buildNumber, architecture: process.arch, viewport: { width: 1248, height: 900 }, layout, settingsGeometry: geometry, settingsSourceSha256: hashFile('client/pages/SettingsPage.vue'), calls: { syntheticSnapshot: 4, syntheticUpdateCheck: 1, syntheticConnectionPrepare: 1, syntheticConnectionStart: 1, syntheticOpenBrowser: 1, syntheticCancel: 1, syntheticModelList: 4, syntheticApiSave: 2, syntheticLogin: 1, syntheticChatGPTSave: 1, realNative: 0, realFeishu: 0, realModel: 0, keychain: 0 }, boundary: 'Production frontend bytes with in-memory synthetic IPC; existing Chrome in a project-owned isolated profile. Does not prove native WebView, signed installation, notarization, first real connection, minimum macOS or sleep/wake.', screenshots };
  writeFileSync(join(out, 'browser-acceptance.json'), JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify({ passed: true, layout, screenshots: screenshots.length, realCalls: 0 }));
} catch (error) {
  writeFileSync(join(profile, 'failure.txt'), String(error) + '\n');
  throw error;
} finally {
  await browser?.close();
  await new Promise(done => server.close(done));
}

async function checkMenubar(browser, main, origin, out, errors) {
  const menu = await browser.newPage();
  menu.on('pageerror', error => errors.push(error.message));
  menu.setDefaultTimeout(5000);
  await menu.setViewportSize({width:366,height:438});
  await menu.goto(origin+'/menubar.html');
  await menu.waitForFunction(()=>globalThis.__menuActions[0]==='ready');
  const update = summary => menu.evaluate(data=>globalThis.__dispatch('vesivo://menubar-summary',data),summary);
  const press = async (name, action) => {
    const before=await menu.evaluate(()=>globalThis.__menuActions.length);
    await menu.getByRole('button',{name}).click();
    assert.deepEqual(await menu.evaluate(n=>globalThis.__menuActions.slice(n),before),[action]);
    if (['settings','tasks','pending','inbox'].includes(action)) {
      await main.evaluate(value=>globalThis.__dispatch('vesivo://menubar',value),action);
      await main.waitForURL('**/#/'+(['pending','inbox'].includes(action)?'conversations':action));
    }
  };
  const actual = await main.evaluate(()=>globalThis.__summary);
  assert.deepEqual(actual,{dark:false,paused:true,sleeping:false,badge:0,pending:0,replies:0,decisions:0,unread:0,due:0,collection:'已暂停',agent:'已暂停'});
  await update(actual);
  await menu.getByText('已全部停止').waitFor();
  await press('继续活动','resume');
  const demo={...actual,paused:false,badge:3,pending:2,replies:2,decisions:1,unread:12,due:2,collection:'收信中',agent:'发送前逐条确认'};
  for (const theme of ['light','dark']) {
    await update({...demo,dark:theme==='dark'});
    await menu.getByText('12 条未读').waitFor();
    await menu.getByText('今天到期 2 项').waitFor();
    assert.equal(await menu.locator('.total strong').innerText(),'2');
    assert.equal((await menu.locator('.detail').innerText()).replace(/\s+/g,' '),'2 条回复待确认 · 1 项待决定');
    assert.equal(await menu.locator('main').evaluate(e=>e.classList.contains('dark')),theme==='dark');
    assert.equal(await menu.locator('main').evaluate(e=>e.scrollHeight<=e.clientHeight+1 && e.scrollWidth===e.clientWidth),true);
    await menu.mouse.move(0,0);
    await menu.screenshot({path:join(out,'screenshots','menubar-'+theme+'.png'),omitBackground:true,animations:'disabled'});
  }
  await press('全部停止','pause');
  await press(/未读消息/,'inbox');
  await main.getByRole('button',{name:'待处理',pressed:true}).waitFor();
  assert.equal(await main.getByRole('button',{name:'新动态'}).count(),0);
  await press(/个会话待处理/,'pending');
  await main.getByRole('button',{name:'待处理',pressed:true}).waitFor();
  await press(/未读消息/,'inbox');
  await main.getByRole('button',{name:'待处理',pressed:true}).waitFor();
  await press(/今天到期/,'tasks');
  await press('设置','settings');
  await press('打开 Vesivo','open');
  await menu.getByRole('button',{name:'更多操作'}).click();
  await menu.keyboard.press('Escape');
  assert.equal(await menu.getByRole('button',{name:/退出 Vesivo/}).count(),0);
  await menu.getByRole('button',{name:'更多操作'}).click();
  await press(/退出 Vesivo/,'quit');
  await menu.keyboard.press('Escape');
  assert.equal(await menu.evaluate(()=>globalThis.__menuActions.at(-1)),'hide');
  assert.deepEqual(await menu.evaluate(()=>globalThis.__vesivoFixtureCalls),[]);
  await menu.close();
}
