// Run after npm run build. Production Vue, ClientService, provisioning, CLI
// parsers and SQLite, with local substitutes for Tauri and Feishu only.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { chromium } from '@playwright/test';
import { ClientService } from '../../../src/client/service.mjs';
import { FeishuCli } from '../../../src/cli/adapter.js';
import { syntheticRuntimeEnvironment } from '../backend/owned-runtime-fixture.mjs';
import { deferred, syntheticScopes } from '../../phase2/fixtures.mjs';

const scratch = resolve('.local/phase4-test');
mkdirSync(scratch, { recursive: true, mode: 0o700 });
const work = mkdtempSync(join(scratch, 'feishu-flow-'));
const dist = resolve('dist'), dataDir = join(work, 'data');
const config = join(dataDir, 'external/v1/feishu/config/config.json');
const appId = 'cli_fixtureApp', openId = 'ou_fixtureAccount';
const storage = new Map(), setup = deferred(), commands = [], pages = [], faults = [];
const output = (value, exitCode = 0) => ({ exitCode, stdout: JSON.stringify(value), stderr: '' });
const envelope = data => output({ ok: true, identity: 'user', data });
let scopes = [], login, registrations = 0, configured = 0, polls = 0;
async function runner({ args, signal }) {
  const key = args.slice(0, 3).join(' ');
  if (key === 'config init --app-id') {
    configured++;
    writeFileSync(config, JSON.stringify({ apps: [{ name: 'vesivo', appId, brand: 'feishu', users: [],
      appSecret: { source: 'keychain', id: 'appsecret:' + appId } }] }), { mode: 0o600 });
    return output({});
  }
  if (key === 'config set dpop') {
    const value = JSON.parse(readFileSync(config));
    value.apps[0].dpopMode = args[3]; writeFileSync(config, JSON.stringify(value));
    return output({});
  }
  if (key === 'auth login --no-wait') {
    login = deferred();
    return output({ device_code: 'synthetic-only', expires_in: 600,
      verification_url: 'https://accounts.feishu.cn/oauth/v1/authorize?user_code=synthetic' });
  }
  if (key === 'auth login --device-code') {
    polls++;
    const current = login;
    signal.addEventListener('abort', () => current.resolve('cancel'), { once: true });
    const action = await current.promise;
    if (action === 'cancel') return { aborted: true };
    if (action === 'expire') return output({ event: 'authorization_failed', error: 'Device code expired, please try again' }, 3);
    const missing = action === 'partial' ? ['im:chat:read'] : [];
    scopes = syntheticScopes.filter(scope => !missing.includes(scope));
    return output({ event: 'authorization_complete', user_open_id: openId, granted: scopes, missing }, missing.length ? 3 : 0);
  }
  if (key === 'auth status --json') return output({
    appId, brand: 'feishu', tokenType: 'DPoP', dpopKeyStatus: 'available', dpopKeyProvider: 'software-file',
    dpopKeySecurityLevel: 'L3', identities: { user: { available: scopes.length > 0, openId, scope: scopes.join(' ') } },
  });
  if (key === 'api GET /open-apis/authen/v1/user_info') return envelope({ open_id: openId, tenant_key: 'fixture', name: '模拟账号' });
  if (key === 'api GET /open-apis/im/v1/chats') {
    const params = JSON.parse(args[args.indexOf('--params') + 1]);
    assert.equal(service.connection.identityState, 'verified');
    if (params.types === 'group') return envelope({ has_more: false, items: [
      { chat_id: 'oc_group', name: '产品讨论群', chat_mode: 'group' },
    ] });
    assert.equal(params.types, 'p2p');
    if (params.page_token === 'second') return envelope({ has_more: false, items: [
      { chat_id: 'oc_second', name: '李明', chat_mode: 'p2p', p2p_target_type: 'user', p2p_target_id: 'ou_second' },
    ] });
    return envelope({ has_more: true, page_token: 'second', items: [{
      chat_id: 'oc_fixture', name: '林悦', chat_mode: 'p2p', p2p_target_type: 'user', p2p_target_id: 'ou_peer',
    }] });
  }
  faults.push('Unexpected CLI action: ' + key); throw Error('Unexpected CLI action');
}

const browser = await chromium.launchPersistentContext(join(work, 'profile'), {
  executablePath: process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: true, viewport: { width: 1248, height: 900 }, env: { ...process.env, TMPDIR: work },
  args: ['--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions', '--disable-breakpad'],
});
const page = browser.pages()[0];
page.setDefaultTimeout(5000);
page.on('pageerror', error => faults.push(error.message));
let events = Promise.resolve();
// The native shell supplies the public model summary alongside worker state.
const fixtureModel = { protocol: 'openai-chat-completions', ready: true, keyConfigured: true, model: 'fixture', fingerprint: 'a'.repeat(64) };
const nativeView = snapshot => ({ ...snapshot, model: fixtureModel });
const options = {
  modelMetadata: fixtureModel, dataDir, environment: syntheticRuntimeEnvironment(dataDir), cliPath: '/synthetic/cli', runner,
  adapterFactory: args => new FeishuCli({ ...args, binaryPath: args.cliPath, runner }),
  credentialStore: storage,
  registrationRequest: async form => {
    if (form.action === 'begin') {
      registrations++;
      return { device_code: 'fixture', user_code: 'fixture', expires_in: 120 };
    }
    assert.equal(form.action, 'poll');
    return setup.promise;
  },
  onState(snapshot) {
    events = events.then(() => page.evaluate(s => globalThis.pushState(s), nativeView(snapshot)));
  },
};
let service = new ClientService(options);
const dialog = page.getByRole('dialog');
const button = name => page.getByRole('button', { name, exact: true });
const click = name => button(name).click();
const screenshot = async name => {
  await page.screenshot({ path: join(work, name + '.png'), animations: 'disabled' });
  assert.ok(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
};
async function until(condition) {
  for (let i = 0; i < 180; ++i) { if (condition()) return; await wait(20); }
  assert.fail(JSON.stringify({ commands, pages, polls, faults, status: service.connection.oauthState }));
}
async function restart() {
  await service.shutdown(); await events;
  service = new ClientService(options);
  await page.goto('https://vesivo.test/');
  await click('开始连接');
}
try {
  await browser.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== 'https://vesivo.test' || !/^\/(assets\/[\w.-]+\.(js|css))?$/.test(url.pathname)) return route.abort();
    return route.fulfill({ path: join(dist, url.pathname === '/' ? 'index.html' : url.pathname) });
  });
  await page.exposeFunction('callService', async request => {
    commands.push(request.method);
    const reply = await service.handle(request);
    if (reply.ok && reply.data?.effect) {
      pages.push(new URL(reply.data.effect.openOfficialUrl).hostname);
      reply.data = reply.data.snapshot;
    }
    if (reply.ok && reply.data?.chats) reply.data = nativeView(reply.data);
    if (reply.ok && reply.data?.snapshot) reply.data.snapshot = nativeView(reply.data.snapshot);
    await events;
    return reply;
  });
  await page.addInitScript(() => {
    const handlers = [], listeners = {};
    globalThis.isTauri = true;
    globalThis.pushState = payload => listeners['vesivo://state']?.({ payload });
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback: fn => handlers.push(fn) - 1,
      invoke: async (cmd, args) => {
        if (cmd === 'plugin:event|listen') { listeners[args.event] = handlers[args.handler]; return args.handler; }
        if (cmd === 'plugin:event|unlisten') return;
        if (cmd !== 'vesivo_call') throw Error('Unexpected IPC');
        return globalThis.callService(args.request);
      },
    };
  });
  await page.goto('https://vesivo.test/');
  await click('开始连接');
  assert.equal(await button('准备独立连接环境').isDisabled(), true);
  await dialog.getByRole('checkbox', { name: /允许 Vesivo 独立保存/ }).check();
  await click('准备独立连接环境'); await click('首次连接并授权');
  await until(() => pages.length === 1);
  assert.deepEqual(pages, ['open.feishu.cn']); assert.equal(polls, 0);
  setup.resolve({ client_id: appId, client_secret: 'synthetic-only' });
  await until(() => polls === 1);
  assert.deepEqual(pages, ['open.feishu.cn', 'accounts.feishu.cn']);
  await click('取消本次引导');
  await until(() => service.connection.oauthState === 'cancelled'); await service.settle();
  // Reproduce the state left by the previous build's check of an absent login.
  await service.handle({ requestId: randomUUID(), method: 'connection.start', params: { mode: 'restore' }, expectedRevision: service.revision });
  assert.equal(service.connection.oauthState, 'needs_authorization');
  await restart(); await dialog.waitFor(); await screenshot('saved-no-login');
  assert.deepEqual(await dialog.locator('button.vs-primary').allTextContents(), ['授权飞书账号']);
  assert.equal(await button('核对连接').count(), 0);
  await click('授权飞书账号'); await until(() => polls === 2); login.resolve('expire');
  await dialog.getByText('授权已过期', { exact: true }).waitFor();
  await click('授权飞书账号'); await until(() => polls === 3); login.resolve('partial');
  await button('确认账号').waitFor(); await screenshot('confirm');
  assert.equal(service.snapshot().connection.identityState, 'awaiting_confirmation');
  assert.equal(await dialog.locator('.vs-dialog-step').count(), 2);
  assert.equal(commands.includes('chats.discover'), false);
  await click('确认账号'); await button('补充读取权限').waitFor();
  assert.equal(await button('查看会话').count(), 0);
  assert.equal(commands.includes('chats.discover'), false);
  await click('补充读取权限'); await until(() => polls === 4); login.resolve('grant');
  await button('查看会话').waitFor(); await screenshot('connected');
  assert.equal(service.snapshot().connection.readReady, true);
  const syncCount = () => commands.filter(command => command === 'chats.discover').length;
  await until(() => syncCount() === 3 && service.snapshot().chats.length === 3);
  await click('查看会话');
  assert.equal(polls, 4); assert.equal(registrations, 1); assert.equal(configured, 1);
  await page.getByRole('heading', { name: '会话', exact: true }).waitFor();
  assert.equal(await button('选择会话').count(), 0);
  assert.ok(service.snapshot().chats.every(c => c.selected));
  const chat = name => page.locator('.vs-chat-choice').filter({ hasText: name });
  const exclude = page.getByRole('switch', { name: '排除此会话' });
  await click('群聊 1'); await chat('产品讨论群').waitFor(); assert.equal(await chat('林悦').count(), 0);
  await click('排除 产品讨论群'); await button('已排除 1').waitFor();
  await click('解除排除 产品讨论群'); await button('已排除 0').waitFor();
  const search = page.getByRole('textbox', { name: '搜索联系人或群聊' });
  await click('全部 3'); await search.fill('林悦'); await chat('林悦').waitFor();
  assert.equal(await chat('产品讨论群').count(), 0); await search.fill('');
  await click('联系人 2'); await chat('李明').waitFor(); await chat('林悦').click();
  assert.equal(await exclude.isChecked(), false);
  await exclude.click(); await button('已排除 1').waitFor();
  await click('刷新会话'); await until(() => syncCount() === 6);
  await click('已排除 1'); await chat('林悦').waitFor(); assert.equal(await chat('李明').count(), 0);
  await restart(); await click('恢复登录'); await until(() => syncCount() === 9); await click('查看会话');
  await chat('林悦').click(); assert.equal(await exclude.isChecked(), true);
  assert.equal(await button('设置策略').count(), 0);
  assert.equal(await button('单独设置策略').count(), 0);
  await page.screenshot({ path: join(work, 'excluded.png') });
  await exclude.click(); await button('已排除 0').waitFor();
  await page.screenshot({ path: join(work, 'included.png') });
  assert.ok(service.snapshot().chats.every(c => c.selected && !c.actions.read_context));
  assert.equal(service.snapshot().readGrants.length, 0);
  assert.equal(service.snapshot().data.messageCount, 0);
  assert.equal(service.snapshot().runtime.paused, true);
  // A recorded login can disappear between launches. One failed restore must
  // surface authorization immediately, even with an old account alias.
  scopes = [];
  await restart(); await click('恢复登录'); await button('授权飞书账号').waitFor();
  assert.equal(await button('恢复登录').count(), 0); assert.equal(polls, 4);
  await click('授权飞书账号'); await until(() => polls === 5); login.resolve('grant');
  await button('查看会话').waitFor(); await until(() => syncCount() === 12);
  assert.ok(service.snapshot().chats.every(c => c.selected));
  assert.equal(registrations, 1); assert.equal(configured, 1);
  await click('查看会话');
  await click('排除 产品讨论群'); await button('已排除 1').waitFor();
  assert.equal(await button('设置全局策略').isDisabled(), true);
  await click('设置全局读取');
  assert.equal(await dialog.getByRole('checkbox').count(), 1);
  assert.ok((await dialog.innerText()).includes('2 个会话'));
  await screenshot('global-read');
  await dialog.getByRole('checkbox').check(); await click('保存全局读取');
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(new Set(service.grants()[0].chatIds),new Set(['oc_fixture','oc_second']));
  await click('设置全局策略');
  const consent = dialog.getByRole('checkbox',{name:/允许将必要的消息/});
  const reviewed = dialog.getByRole('checkbox',{name:/我已核对/});
  await dialog.getByRole('checkbox',{name:'在原会话回复'}).check();
  const source = 'https://fixture.feishu.cn/docx/doc_fixture000';
  await dialog.getByRole('checkbox',{name:'查找指定资料'}).check();
  await dialog.locator('#policy-documents').fill(source);
  await consent.check();await reviewed.check();
  await screenshot('global-policy');await click('保存全局策略');await dialog.waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.policies.length,2);
  assert.ok(service.snapshot().agent.policies.every(p=>p.inherited&&p.actions.includes('reply')));
  await click('解除排除 产品讨论群');await button('已排除 0').waitFor();
  assert.equal(service.snapshot().agent.policies.filter(p=>!p.revoked).length,3);
  await chat('林悦').click();
  const access=page.getByText('跟随全局',{exact:true});
  assert.equal(await access.count(),2);
  await page.screenshot({path:join(work,'defaults.png')});
  await click('单独设置读取'); await dialog.locator('#read-windows').fill('4');
  await dialog.getByRole('checkbox').check(); await click('保存单独读取');
  await button('恢复全局读取').waitFor();
  await click('单独设置策略');
  assert.equal(await dialog.locator('#policy-documents').inputValue(),source);
  await dialog.getByRole('checkbox',{name:'在原会话回复'}).uncheck();
  await reviewed.check();await click('保存会话策略');await button('恢复全局策略').waitFor();
  await button('单独设置 1').waitFor();
  assert.equal(service.snapshot().agent.policies.filter(p=>!p.inherited).length,1);
  await page.screenshot({path:join(work,'custom.png')});
  await click('禁止读取');await page.getByText('已禁止',{exact:true}).waitFor();
  await click('恢复全局读取');await click('停用此会话策略');
  await page.getByText('已停用',{exact:true}).waitFor();
  await click('恢复全局策略');await button('单独设置 0').waitFor();
  assert.equal(await access.count(),2);
  await click('撤销全局策略');await button('撤销全局策略').waitFor({state:'hidden'});
  await click('撤销全局读取');await button('撤销全局读取').waitFor({state:'hidden'});
  assert.equal(service.snapshot().agent.defaultPolicy,null);
  assert.equal(service.snapshot().readGrants.filter(g=>g.decision==='allowed').length,0);
  assert.ok(!commands.includes('reading.run')&&!commands.includes('agent.configure'));
  assert.equal(service.snapshot().data.messageCount,0);
  assert.deepEqual(faults, []);
  console.log(JSON.stringify({ work, registrations, configured, pages, polls, commands, included: 3, messages: 0 }));
} catch (error) {
  console.error({ work, commands, pages, faults, oauth: service.connection.oauthState });
  await page.screenshot({ path: join(work, 'failure.png') });
  throw error;
} finally {
  setup.resolve({ error: 'access_denied' }); login?.resolve('cancel');
  await service.shutdown(); await events; await browser.close();
}
