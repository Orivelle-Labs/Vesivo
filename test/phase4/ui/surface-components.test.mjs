import test from 'node:test';
import assert from 'node:assert/strict';
import { h } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { surface } from './surface-fixture.mjs';

test('a surface keeps one visible heading, its live count and the named busy close control', async () => {
  const Header = surface('DialogHeader', () => null);
  const html = await renderToString(h(Header, {
    title:'记忆整理建议', closeLabel:'关闭整理建议', disabled:true,
  }, () => h('span', {'aria-live':'polite'}, '2 组待处理')));
  assert.match(html, /<h2 aria-hidden="true">记忆整理建议<\/h2>.*<span aria-live="polite">2 组待处理<\/span>/);
  assert.match(html, /<button type="button" class="cross" aria-label="关闭整理建议" disabled>/);
});

test('memory and address suggestions keep distinct labels and disable only the unavailable directions', async () => {
  const Pager = surface('SuggestionPager', () => null);
  for (const subject of ['', '称呼建议']) {
    for (const [index, busy, previous, next] of [[0,false,true,false],[1,false,false,false],[2,false,false,true],[1,true,true,true]]) {
      const html = await renderToString(h(Pager, { index, count:3, busy, subject }));
      const controls = [...html.matchAll(/<button type="button" aria-label="([^"]+)"( disabled)?>/g)];
      assert.deepEqual(controls.map(m => [m[1], !!m[2]]), [['上一条'+subject, previous], ['下一条'+subject, next]]);
      assert.ok(html.includes((index+1)+' / 3'));
    }
  }
});
