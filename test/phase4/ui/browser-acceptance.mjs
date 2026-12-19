/** Production frontend with synthetic IPC only; never a native/signing/account acceptance. */
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve, join, extname, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const helpOnly = process.argv.includes('--help-only');
const dist = join(root, 'dist');
const scratch = join(root, '.local/phase4-test');
const out = join(root, 'evidence/phase4/ui');
mkdirSync(scratch, { recursive: true, mode: 0o700 });
mkdirSync(join(out, 'screenshots'), { recursive: true });
const profile = mkdtempSync(join(scratch, 'browser-'));
mkdirSync(join(profile, 'tmp'), { mode: 0o700 });
const release = JSON.parse(readFileSync(join(root, 'config/release.json')));
const hashFile = path => createHash('sha256').update(readFileSync(join(root, path))).digest('hex');
const server = createServer((request, response) => {
  const path = resolve(dist, '.' + new URL(request.url, 'http://localhost').pathname);
  if (!path.startsWith(dist + sep) && path !== dist) { response.writeHead(403); response.end(); return; }
  try {
    const target = path === dist ? join(dist, 'index.html') : path;
    response.setHeader('Content-Type', ({ '.html': 'text/html', '.js': 'application/javascript', '.css': 'text/css', '.svg':'image/svg+xml' })[extname(target)] ?? 'application/octet-stream');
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
      data: { messageCount: 0, bodyCount: 0, operationCount: 0, unknownCount: 0, taskCount: 0, memoryCount: 0 }, model: null,
      agent: { enabled: false, status: 'disabled', modelFingerprint: null, budget: { maxModelCalls: 20, maxToolCalls: 40, maxTokens: 20000, maxDurationMs: 120000, maxWrites: 6, maxFollowUps: 2, followUpCooldownMs: 60000, activeHoursStart: 8, activeHoursEnd: 22 }, policies: [], tasks: [], memories: [], approvals: [] },
    };
    globalThis.isTauri = true;
    globalThis.__vesivoFixtureCalls = [];
    let callback = 0;
    globalThis.__TAURI_INTERNALS__ = {
      transformCallback: () => ++callback,
      invoke: async (command, args) => {
        if (command === 'plugin:event|listen') return 1;
        if (command === 'plugin:event|unlisten') return;
        if (command !== 'vesivo_call') throw Error('Synthetic IPC command refused');
        globalThis.__vesivoFixtureCalls.push(args.request);
        if (args.request.method === 'connection.prepare' && args.request.params.acceptIndependentStorage === true) {
          snapshot.connection.independentStorageAccepted = true;
          snapshot.revision++;
        }
        return { requestId: args.request.requestId, revision: snapshot.revision, ok: true, data: structuredClone(snapshot) };
      },
    };
  });
  const page = browser.pages()[0];
  const pageErrors = [];
  page.on('pageerror', error => pageErrors.push(error.message));
  const capture = async name => {
    const path = join(out, 'screenshots', name + '.png');
    await page.screenshot({ path });
    screenshots.push({ path: 'evidence/phase4/ui/screenshots/' + name + '.png', sha256: createHash('sha256').update(readFileSync(path)).digest('hex') });
  };
  await page.goto(origin + (helpOnly ? '/#/settings' : '/'));
  await page.getByRole('button', { name: helpOnly ? '使用与恢复' : '开始连接' }).waitFor();
  assert.deepEqual(await page.evaluate(() => globalThis.__vesivoFixtureCalls.map(request => request.method)), ['snapshot']);
  const layout = await page.evaluate(() => ({
    sidebar: document.querySelector('.vs-sidebar').getBoundingClientRect().width,
    toolbar: document.querySelector('.vs-toolbar')?.getBoundingClientRect().height ?? 0,
    navigation: document.querySelectorAll('.vs-sidebar a.vs-nav-item').length,
    accent: getComputedStyle(document.querySelector('#vesivo-ui')).getPropertyValue('--vs-accent').trim(),
  }));
  assert.deepEqual(layout, { sidebar: 176, toolbar: helpOnly ? 54 : 0, navigation: 5, accent: '#375a7d' });
  if (!helpOnly) {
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
    const consent = connection.getByRole('checkbox', { name: /允许 Vesivo 独立保存飞书配置和凭据/ });
    const prepare = connection.getByRole('button', { name: '准备独立连接环境' });
    const colors = () => prepare.evaluate(button => {
      const { backgroundColor, color, opacity } = getComputedStyle(button);
      return { backgroundColor, color, opacity };
    });
    await prepare.waitFor();
    for (const theme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction(value => document.documentElement.dataset.vsTheme === value, theme);
      await page.mouse.move(0, 0);
      assert.equal(await consent.isChecked(), false);
      assert.equal(await prepare.isDisabled(), true);
      const disabled = await colors();
      assert.notEqual(disabled.backgroundColor, await connection.evaluate(dialog => getComputedStyle(dialog).backgroundColor));
      assert.notEqual(disabled.backgroundColor, 'rgba(0, 0, 0, 0)');
      await prepare.hover();
      assert.deepEqual(await colors(), disabled, theme + ' disabled button must retain its colors on hover');
      await consent.check();
      assert.equal(await prepare.isEnabled(), true);
      const enabled = await colors();
      assert.ok(Number(enabled.opacity) > Number(disabled.opacity));
      await prepare.hover();
      assert.notEqual((await colors()).backgroundColor, enabled.backgroundColor);
      await consent.uncheck();
      assert.equal(await prepare.isDisabled(), true);
    }
    await page.emulateMedia({ colorScheme: 'light' });
    await page.waitForFunction(() => document.documentElement.dataset.vsTheme === 'light');
    assert.doesNotMatch(await connection.textContent(), /存储与权限|授权窗口诊断|查看本机诊断/);
    assert.deepEqual(await page.evaluate(() => globalThis.__vesivoFixtureCalls.map(request => request.method)), ['snapshot']);
    await capture('connection-consent-light');
    await consent.check();
    await prepare.click();
    const first = page.getByRole('button', { name: '首次连接并授权' });
    await first.waitFor();
    assert.doesNotMatch(await connection.textContent(), /授权窗口诊断|查看本机诊断/);
    assert.equal(await page.locator('.vs-dialog-step.done small').first().innerText(), '独立环境已就绪');
    assert.match(await first.getAttribute('class'), /vs-primary/);
    await capture('connection-light');
    await first.click();
    assert.deepEqual(await page.evaluate(() => globalThis.__vesivoFixtureCalls.map(({ method, params }) => ({ method, params }))), [{ method: 'snapshot', params: {} }, { method: 'connection.prepare', params: { acceptIndependentStorage: true } }, { method: 'connection.start', params: { mode: 'create' } }]);
    await page.getByRole('button', { name: '关闭', exact: true }).click();
    await page.getByRole('link', { name: '设置', exact: true }).click();
  }
  await page.getByText(`${release.version} · build ${release.buildNumber}`, { exact: true }).waitFor();
  if (!helpOnly) await capture('settings-light');
  await page.getByRole('button', { name: '使用与恢复' }).click();
  await page.getByRole('heading', { name: '使用与恢复' }).waitFor();
  await capture(helpOnly ? 'help-light-corrected' : 'help-light');
  for (const summary of ['飞书连接与组织审批', '选择模型与上下文传输', '委托、接管与预算', '菜单栏、睡眠与退出', '手动升级、备份与恢复', '本机数据、卸载与彻底清除']) {
    await page.locator('summary').getByText(summary, { exact: true }).click();
  }
  const dialog = page.getByRole('dialog');
  const geometry = await dialog.evaluate(element => ({ width: element.clientWidth, scrollWidth: element.scrollWidth, height: element.clientHeight, scrollHeight: element.scrollHeight, overflow: getComputedStyle(element).overflowY }));
  assert.ok(geometry.scrollWidth <= geometry.width + 1, 'help must wrap horizontally');
  assert.ok(geometry.scrollHeight <= geometry.height || ['auto', 'scroll'].includes(geometry.overflow), 'expanded help remains vertically accessible');
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.waitForFunction(() => document.documentElement.dataset.vsTheme === 'dark');
  assert.equal(await page.locator('#vesivo-ui').evaluate(element => getComputedStyle(element).getPropertyValue('--vs-accent').trim()), '#97a9bb');
  await dialog.evaluate(element => { element.scrollTop = 0; });
  await capture(helpOnly ? 'help-dark-corrected' : 'help-dark');
  assert.deepEqual(pageErrors, []);
  const report = { schemaVersion: 1, evidenceType: 'offline_browser', scope: helpOnly ? 'help_copy_correction_only' : 'first_use_and_help', passed: true, recordedAt: new Date().toISOString(), productVersion: release.version, buildNumber: release.buildNumber, architecture: process.arch, viewport: { width: 1248, height: 900 }, layout, expandedHelpGeometry: geometry, helpSourceSha256: hashFile('client/components/ReleaseHelpDialog.vue'), calls: { syntheticSnapshot: 1, syntheticConnectionPrepare: helpOnly ? 0 : 1, syntheticConnectionStart: helpOnly ? 0 : 1, realNative: 0, realFeishu: 0, realModel: 0, keychain: 0 }, boundary: 'Production frontend bytes with in-memory synthetic IPC; existing Chrome in a project-owned isolated profile. Does not prove native WebView, signed installation, notarization, first real connection, minimum macOS or sleep/wake.', screenshots };
  writeFileSync(join(out, helpOnly ? 'browser-help-correction.json' : 'browser-acceptance.json'), JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify({ passed: true, layout, screenshots: screenshots.length, realCalls: 0 }));
} catch (error) {
  writeFileSync(join(profile, 'failure.txt'), String(error) + '\n');
  throw error;
} finally {
  await browser?.close();
  await new Promise(done => server.close(done));
}
