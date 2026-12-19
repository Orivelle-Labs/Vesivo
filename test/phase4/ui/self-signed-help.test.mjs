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
  assert.ok(rendered.includes('未经 Apple 公证')); assert.ok(rendered.includes('系统可能不信任')); assert.ok(rendered.includes('macOS 15 尚未实测'));
  assert.ok(rendered.includes('仅批准打开 Vesivo')); assert.ok(rendered.includes('不要移除下载隔离属性'));
});
test('version/build and self-signed disclosure are bindings, not fixed release text', t => {
  const changed = structuredClone(release); changed.version = '1.2.3'; changed.buildNumber = '17';
  assert.ok(fixture(t, changed).includes('Vesivo 1.2.3 · build 17'));
  changed.distribution = 'developer-id-notarized-dmg';
  assert.ok(!fixture(t, changed).includes(release.signing.certificateSha256));
});
test('help separates SDK file credentials and API Keychain from read-only host Codex authentication', t => {
  const rendered = fixture(t, release);
  for (const phrase of [
    'API', '专用钥匙串', '文件主密钥', '加密凭据', '软件 DPoP', '凭据文件权限 0600', '不使用宿主 Keychain/Secure Enclave 项',
    'Codex 只读复用本机已有鉴权', '配置、指令、插件和运行目录独立管理', '隔离 SDK 仅在内存中使用访问令牌',
    '不复制整份宿主鉴权文件', '不使用宿主刷新令牌或代为续期', '不沿用普通浏览器 Cookie', '核对和保存不会调用模型',
    '清除本地配置', '删除 Vesivo 自有飞书登录、Codex 隔离目录和配置', '本机 Codex 鉴权始终只读', '不改动其他应用的凭据',
  ]) assert.ok(rendered.includes(phrase), phrase);
  assert.ok(!rendered.includes('官方共享登录不包含在该目录备份中'));
  assert.ok(!rendered.includes('官方 file 登录'));
  assert.ok(!rendered.includes('保留 Vesivo 自有 Codex 登录'));
});
