import assert from 'node:assert/strict';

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
  await page.goto(origin + '/');
  await finished();
  await page.emulateMedia({reducedMotion:'no-preference'});
  await page.clock.resume();
  console.log('Cold launch, live window handoff, skip, menu navigation, wake, web and reduced motion passed.');
}
