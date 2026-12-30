import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Exercise the built main window using the same isolated IPC fixture as updates.
export async function checkLaunch(page, origin) {
  const mark = page.locator('.vs-launch-mark');
  const shell = page.locator('.vs-window');
  const opening = async () => {
    assert.equal(await mark.count(), 1);
    assert.equal(await shell.getAttribute('inert'), '');
  };
  const finished = async () => {
    assert.equal(await mark.count(), 0);
    assert.equal(await shell.getAttribute('inert'), null);
    assert.equal(await page.locator('.vs-brand-symbol').isVisible(), true);
    assert.doesNotMatch(await page.locator('#vesivo-ui').getAttribute('style') ?? '', /--launch-/);
  };
  await page.clock.pauseAt(new Date(Date.now() + 60_000));
  await page.goto(origin + '/');
  await opening();
  assert.equal(await page.locator('.vo .panels .card').count(), 4);
  assert.equal(await page.evaluate(() => window.calls[0]?.method), 'update.check');
  // Sample exact cue times, independent of the synthetic 16ms frame grid.
  let elapsed = 0;
  const at = async ms => {
    await page.clock.fastForward(ms - elapsed);
    elapsed = ms;
  };
  const checkWings = async (ms, left, right) => {
    await at(ms);
    // Top edge of each wing in the 336px canvas. Allow for antialiasing.
    const tops = await mark.evaluate(el => {
      const half = el.width / 2;
      const ctx = el.getContext('2d');
      return [0, half].map(x => {
        const { data } = ctx.getImageData(x, 0, half, el.height);
        for (let i = 3; i < data.length; i += 4) {
          if (data[i] > 127) return Math.floor(i / (4 * half));
        }
        return -1;
      });
    });
    assert.ok(Math.abs(tops[0] - left) <= 1 && Math.abs(tops[1] - right) <= 1,
      `wing heights at ${ms}ms: ${tops}`);
  };
  await checkWings(153, 102, 57);
  await at(300);
  assert.equal(await mark.evaluate(el => {
    const ctx = el.getContext('2d');
    return ctx.getImageData(168, 192, 1, 1).data[3] > 0;
  }), true, 'the wings are visible during startup');
  await checkWings(350, 137, 115);
  await checkWings(500, 135, 109);
  await at(880);
  assert.equal(await mark.evaluate(el => el.classList.contains('formed')), false, 'the tail is still forming');
  await at(910);
  assert.match(await mark.evaluate(el => getComputedStyle(el).backgroundImage), /vesivo-mark/);
  const held = await mark.boundingBox();
  await at(1154);
  assert.deepEqual(await mark.boundingBox(), held, 'the full logo stays in place before flight');
  await at(1200);
  const flying = await mark.boundingBox();
  assert.ok(flying.x < held.x && flying.width < held.width, 'the logo moves and shrinks after the hold');
  await at(1503); // Last millisecond before the sidebar takes over.
  const offset = await page.evaluate(() => {
    const center = selector => {
      const b = document.querySelector(selector).getBoundingClientRect();
      return [b.x + b.width / 2, b.y + b.height / 2];
    };
    const [x, y] = center('.vs-launch-mark'), [u, v] = center('.vs-brand-symbol');
    return Math.hypot(x - u, y - v);
  });
  assert.ok(offset < .1, 'mark lands on the measured brand position, offset ' + offset);
  await at(1696);
  assert.equal(await mark.isVisible(), false);
  assert.equal(await page.locator('.vs-brand-symbol').isVisible(), true);
  const cards = await page.locator('.vo .panels .card').evaluateAll(els => els.map(el => +getComputedStyle(el).opacity));
  assert.ok(cards.every((value, i) => value > 0 && value < 1 && (!i || value < cards[i - 1])));
  await at(1896);
  await finished();
  assert.equal(await page.locator('.vo').evaluate(el => getComputedStyle(el).animationName), 'none');
  await page.evaluate(() => window.menuAction('settings'));
  assert.equal(new URL(page.url()).hash, '#/settings');
  await page.goBack();
  await finished();

  // A late account alias changes RouterView's key during the card reveal.
  await page.goto(origin + '/?late');
  await opening();
  await page.clock.fastForward(1696);
  const firstCard = page.locator('.panels .inbox');
  const opacity = () => firstCard.evaluate(el => getComputedStyle(el).opacity);
  const before = await opacity();
  assert.ok(+before > 0 && +before < 1);
  await page.evaluate(() => {
    window.initialOverview = document.querySelector('.vo');
    window.deliverSnapshot();
  });
  assert.equal(await page.evaluate(() => window.initialOverview.isConnected), false);
  assert.equal(await opacity(), before);
  await page.clock.fastForward(200);
  await finished();
  assert.equal(await opacity(), '1');

  await page.goto(origin + '/?pointer');
  await opening();
  const target = await page.locator('.vs-nav-item[href$="/settings"]').boundingBox();
  await page.mouse.click(target.x + 10, target.y + 10);
  await finished();
  assert.equal(new URL(page.url()).hash, '#/overview', 'skip does not click an invisible link');

  await page.goto(origin + '/?keyboard');
  await opening();
  await page.clock.fastForward(1000);
  assert.equal(await page.locator('.vs-launch-mark.formed').isVisible(), true);
  await page.keyboard.press('Escape');
  await finished();
  await page.goto(origin + '/?menu');
  await opening();
  await page.evaluate(() => window.menuAction('settings'));
  await finished();
  assert.equal(new URL(page.url()).hash, '#/settings');

  await page.goto(origin + '/?blur');
  await opening();
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await finished();
  await page.goto(origin + '/?resize');
  await opening();
  await page.evaluate(() => window.dispatchEvent(new Event('resize')));
  await finished();
  await page.goto(origin + '/#/settings');
  await finished();
  await page.goto(origin + '/?web');
  await finished();
  await page.goto(origin + '/?motion');
  await opening();
  await page.emulateMedia({reducedMotion:'reduce'});
  await mark.waitFor({state:'detached'});
  await finished();
  // The mocked clock stubs performance.getEntriesByType. Observe actual
  // bundle requests outside the page instead.
  let requested = false;
  const observeModule = request => { if (request.url().includes('/brand-mark-')) requested = true; };
  page.on('request', observeModule);
  await page.goto(origin + '/', {waitUntil:'networkidle'});
  await finished();
  assert.equal(requested, false, 'reduced motion leaves the optional renderer unloaded');
  await page.emulateMedia({reducedMotion:'no-preference'});
  await checkBrandMotion(page, origin);
  page.off('request', observeModule);
  assert.equal(requested, true, 'the interactive window requested the optional renderer');
  await checkTrayCard(page, origin);
  await page.clock.resume();
  console.log('Cold launch, live window handoff, skip, menu navigation, wake, web and reduced motion passed.');
}

async function checkTrayCard(page, origin) {
  const viewport = page.viewportSize();
  await page.setViewportSize({width:366,height:438});
  await page.goto(origin + '/menubar.html');
  const mark = page.locator('header .vs-brand-mark');
  const image = mark.locator('img'), svg = mark.locator('svg'), path = svg.locator('path');
  const cue = () => mark.getAttribute('data-motion');
  const open = () => page.evaluate(() => window.cardEvent('opened'));
  const summary = {dark:false, paused:false, sleeping:false, pending:2, replies:2, decisions:1,
    unread:12, due:2, collection:'收信中', agent:'发送前逐条确认'};
  const update = changes => page.evaluate(data => window.cardEvent('summary',data), {...summary,...changes});
  await update({});
  const box = await image.boundingBox();
  assert.equal(box.width, 42);
  assert.equal(await cue(), null, 'the preloaded card is still');
  await open();
  await svg.waitFor();
  assert.equal(await cue(), 'wing');
  const resting = await path.getAttribute('d');
  await page.clock.fastForward(306);
  assert.notEqual(await path.getAttribute('d'), resting);
  assert.deepEqual(await svg.boundingBox(), box);
  await update({dark:true, unread:13});
  assert.equal(await cue(), 'wing', 'a summary refresh does not interrupt the wing beat');
  await page.clock.fastForward(374);
  assert.equal(await cue(), null);
  await page.mouse.move(box.x + 12, box.y + 12);
  await page.clock.fastForward(160);
  assert.equal(await cue(), 'tilt');
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  assert.equal(await cue(), null);
  await open();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  assert.equal(await cue(), 'wing', 'a reused card animates after focus arrives');
  await update({sleeping:true});
  assert.equal(await cue(), null);
  await update({sleeping:false});
  await page.clock.fastForward(180_000);
  assert.equal(await cue(), 'wing', 'the idle wing beat resumes after waking');
  await page.emulateMedia({reducedMotion:'reduce'});
  await svg.waitFor({state:'hidden'});
  await open();
  assert.equal(await cue(), null);
  assert.deepEqual(await image.boundingBox(), box);
  for (const width of [366,304]) {
    await page.setViewportSize({width,height:438});
    await update({pending:10000, replies:10000, decisions:10000, dark:width === 304});
    assert.equal(await page.locator('.total strong').innerText(), '9999+');
    assert.equal(await page.locator('.detail').evaluate(el => el.scrollWidth <= el.clientWidth), true);
    const lake = await page.locator('.landscape').boundingBox();
    const cover = await page.locator('.cover').boundingBox();
    assert.ok(Math.abs(lake.width / lake.height - 800 / 190) < .01, 'the lake keeps its SVG proportions');
    assert.ok(lake.x + lake.width >= cover.x + cover.width && lake.height === cover.height);
  }
  await page.emulateMedia({reducedMotion:'no-preference'});
  await page.setViewportSize(viewport);
  console.log('Tray card opening, hover, focus, reduced motion and landscape proportions passed.');
}

async function checkBrandMotion(page, origin) {
  await page.goto(origin + '/?late#/conversations', {waitUntil:'networkidle'});
  const mark = page.locator('.vs-brand-mark');
  const image = mark.locator('img'), svg = mark.locator('svg'), path = svg.locator('path');
  const word = page.locator('.vs-brand span');
  const box = await image.boundingBox(), label = await word.boundingBox();
  const cue = () => mark.getAttribute('data-motion');
  const advance = ms => page.clock.fastForward(ms);
  const still = async () => {
    assert.equal(await cue(), null);
    assert.equal(await svg.isVisible(), false);
    assert.equal(await image.evaluate(el => getComputedStyle(el).opacity), '1');
    assert.deepEqual(await image.boundingBox(), box);
    assert.deepEqual(await word.boundingBox(), label);
  };
  assert.equal(box.width, 33);
  assert.equal(await mark.evaluate(el => {
    const r = el.getBoundingClientRect();
    return document.elementFromPoint(r.x+r.width/2,r.y+r.height/2) === el && el.hasAttribute('data-tauri-drag-region');
  }), true);
  // The next delay is sampled at each wing beat, even if no input occurs.
  await page.evaluate(() => {
    window.dispatchEvent(new Event('blur'));
    Math.random = () => 0;
    window.dispatchEvent(new Event('focus'));
    Math.random = () => .9999999;
  });
  await advance(30_000);
  await page.evaluate(() => {
    window.initialConversation = document.querySelector('.vc-workspace');
    window.deliverSnapshot();
  });
  assert.equal(await page.evaluate(() => window.initialConversation.isConnected), false);
  await advance(29_999);
  await still();
  await advance(1);
  assert.equal(await cue(), 'wing', 'a snapshot during the idle period must not reset the clock');
  const resting = await path.getAttribute('d');
  const original = readFileSync('client/assets/vesivo-mark.svg', 'utf8').match(/ d="([^"]+)"/)[1];
  assert.equal(resting.replace(/\s/g, ''), original.replace(/\s/g, ''), 'the animated path starts on the static logo');
  await advance(306);
  assert.notEqual(await path.getAttribute('d'), resting);
  assert.deepEqual(await svg.boundingBox(), box);
  assert.deepEqual(await word.boundingBox(), label);
  await advance(374);
  await still();
  await advance(180_000 - 681);
  await still();
  await advance(1);
  assert.equal(await cue(), 'wing');
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await still();
  await advance(180_000);
  await still();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  const enter = () => page.mouse.move(box.x+10,box.y+10);
  const exit = () => page.mouse.move(400,300);
  await enter();
  await advance(100);
  await exit();
  await advance(200);
  await still();
  await enter();
  await advance(160);
  assert.equal(await cue(), 'tilt');
  await advance(185);
  assert.match(await path.getAttribute('transform'), /rotate\(7\)/);
  assert.deepEqual(await word.boundingBox(), label);
  await advance(355);
  await still();
  await exit();
  await enter();
  await page.mouse.down();
  await advance(200);
  await still();
  await page.mouse.up();
  await exit();
  const search = page.locator('.searchbar input');
  await search.fill('青雀');
  await advance(180_000);
  await enter();
  await advance(200);
  await still();
  await exit();
  await search.press('Enter');
  await advance(180_000);
  assert.equal(await cue(), 'wing');
  await page.emulateMedia({reducedMotion:'reduce'});
  await page.locator('.vs-brand-mark[data-motion]').waitFor({state:'detached'});
  await enter();
  await advance(200);
  await still();
  await advance(180_000);
  await still();
  await exit();
  await page.emulateMedia({reducedMotion:'no-preference'});
  console.log('Sidebar mark, random 60–180s delays, hover, drag, typing, blur and reduced motion passed.');
}
