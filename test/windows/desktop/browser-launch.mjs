import assert from 'node:assert/strict';

// Run the same read-only observer embedded by the Windows acceptance feature
// against the built Vue app in a local browser. Native WebView2 is verified
// separately. No request for this synthetic origin leaves the loopback server.
export async function checkWindowsLaunch(page, server) {
  const origin = 'http://tauri.localhost';
  await page.route(origin + '/**', async route => {
    const { pathname } = new URL(route.request().url());
    const response = await route.fetch({ url: server + pathname, maxRedirects: 0 });
    await route.fulfill({ response });
  });
  await page.addInitScript({ path: 'src-tauri/src/windows_acceptance/launch.js' });
  for (const reduced of [false, true]) {
    await page.emulateMedia({ reducedMotion: reduced ? 'reduce' : 'no-preference' });
    await page.goto(origin + '/');
    const root = page.locator('#vesivo-ui[aria-label="Vesivo Windows 客户端"]');
    await root.locator('.vs-window.vs-windows').waitFor();
    assert.equal(await root.locator('.vs-traffic').count(), 0);
    await page.clock.runFor(1650);
    assert.equal(await page.evaluate(mode => window.__vesivoLaunch(mode), reduced), 1);
  }
  await page.locator('a[href="#/settings"]').click();
  await page.getByText('收起到系统托盘', { exact: true }).waitFor();
  const updates = page.getByRole('region', { name: '软件更新' });
  await updates.getByText('Windows 工程版暂未开放在线更新。', { exact: true }).waitFor();
  assert.doesNotMatch(await updates.innerText(), /DMG|自动检查并下载/);
  assert.equal(await updates.locator('button').count(), 0);
  await page.clock.fastForward(120 * 60_000);
  assert.deepEqual(await page.evaluate(() => window.calls.filter(c => c.method.startsWith('update.'))), []);
  await page.locator('a[href="#/conversations"]').click();
  await page.locator('.searchbar').getByText('Ctrl+K', { exact: true }).waitFor();
  await page.keyboard.press('Control+k');
  assert.equal(await page.locator('.searchbar input').evaluate(el => document.activeElement === el), true);
  for (const blocked of [false, true]) {
    await page.goto(origin + (blocked ? '/?blocked' : '/'));
    await page.locator('a[href="#/settings"]').click();
    const button = name => page.getByRole('button', { name, exact: true });
    await button('管理数据').click();
    await button('删除正文').waitFor();
    assert.equal(await button('删除正文').isEnabled(), true);
    assert.equal(await button('清除配置').isDisabled(), blocked);
    assert.equal(await button('彻底清除').isDisabled(), blocked);
    assert.equal(await page.getByText(/飞书专用服务未就绪。清除配置/).count(), Number(blocked));
  }
  console.log('Windows launch, reduced motion, disabled updates, tray preference, Ctrl+K and offline cleanup controls passed.');
}
