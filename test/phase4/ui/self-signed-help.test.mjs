import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';

const release = JSON.parse(readFileSync(new URL('../../../config/release.json', import.meta.url)));
const { descriptor, errors } = parse(readFileSync(new URL('../../../client/components/ReleaseHelpDialog.vue', import.meta.url), 'utf8'));
assert.deepEqual(errors, []);
const render = Vue.compile(descriptor.template.content);
function node(kind, value = '') { return { kind, text: value, children: [], parent: null }; }
const text = target => target.text + target.children.map(text).join('');
function fixture(t, config) {
  const renderer = Vue.createRenderer({
    createElement: kind => node(kind), createText: value => node('text', value), createComment: () => node('comment'),
    setText: (target, value) => { target.text = value; }, setElementText: (target, value) => { target.text = value; target.children = []; }, patchProp() {},
    insert(child, parent, anchor) { child.parent = parent; const index = parent.children.indexOf(anchor); if (index < 0) parent.children.push(child); else parent.children.splice(index, 0, child); },
    remove(child) { const index = child.parent?.children.indexOf(child) ?? -1; if (index >= 0) child.parent.children.splice(index, 1); },
    parentNode: target => target.parent, nextSibling: target => target.parent?.children[target.parent.children.indexOf(target) + 1] ?? null,
  });
  const Modal = { props: ['description'], setup: (props, { slots }) => () => Vue.h('section', [Vue.h('p', props.description), slots.default?.()]) };
  const root = node('root');
  const app = renderer.createApp({ components: { Modal }, setup: () => ({ open: true, release: config, selfSigned: config.distribution === 'self-signed-dmg' }), render });
  app.mount(root); t.after(() => app.unmount());
  return text(root);
}
test('actual help template displays the configured build and self-signed certificate without claiming Apple trust or macOS15 evidence', t => {
  const rendered = fixture(t, release);
  assert.ok(rendered.includes(`build ${release.buildNumber}`)); assert.ok(rendered.includes('最低声明 macOS 15.0+'));
  assert.ok(rendered.includes(release.signing.subject)); assert.ok(rendered.includes(release.signing.certificateSha256));
  assert.ok(rendered.includes('未经过 Apple 公证')); assert.ok(rendered.includes('不代表系统默认信任')); assert.ok(rendered.includes('macOS15尚未实测'));
  assert.ok(rendered.includes('仅对这一个 Vesivo 手动批准')); assert.ok(rendered.includes('不要移除下载隔离属性'));
});
test('version/build and self-signed disclosure are bindings, not fixed release text', t => {
  const changed = structuredClone(release); changed.version = '1.2.3'; changed.buildNumber = '17';
  assert.ok(fixture(t, changed).includes('Vesivo 1.2.3 · build 17'));
  changed.distribution = 'developer-id-notarized-dmg';
  assert.ok(!fixture(t, changed).includes(release.signing.certificateSha256));
});
test('help distinguishes SDK file credentials from API Keychain and does not promise host login reuse', t => {
  const rendered = fixture(t, release);
  for (const phrase of ['API', '专用钥匙串', '文件主密钥', '加密凭据', '软件 DPoP', '官方 file 登录', '认证文件 0600', '不复用宿主的配置、登录、AGENTS', '不沿用普通浏览器 Cookie', '登录/保存不推理', '清除本地配置', '保留 Vesivo 自有 Codex 登录']) assert.ok(rendered.includes(phrase), phrase);
  assert.ok(!rendered.includes('官方共享登录不包含在该目录备份中'));
});
