import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';

function mount(t, name, props = {}, client = {}) {
  const source = readFileSync(new URL('../../../client/components/' + name + '.vue', import.meta.url), 'utf8');
  const { descriptor, errors } = parse(source);
  assert.deepEqual(errors, []);
  const render = Vue.compile(descriptor.template.content);
  const Modal = { setup: (_props, { slots }) => () => Vue.h('div', slots.default?.()) };
  const ChoiceMenu = { setup: () => () => Vue.h('select') };
  const component = componentScript(descriptor, {
    vue: Vue, './Modal.vue':{default:Modal}, '../components/ChoiceMenu.vue':{default:ChoiceMenu},
    '../stores/client': {useClientStore: () => client}, '../model-state': {savedModelName: () => 'fixture'},
  });
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const ui = scope.run(() => component.setup(props, { expose() {} }));
  return { ui, html: () => renderToString(Vue.createSSRApp({ components: {Modal,ChoiceMenu}, setup: () => ({...ui}), render })) };
}

test('agent setting is opt-in and keeps existing scope and delivery, opening permission selection only after save', async t => {
  for (const enabled of [false,true]) {
    const calls = [];
    const settings = {scope:'both',delivery:'auto',...(enabled ? {cloudDocuments:true} : {})};
    const client = Vue.reactive({
      replies:settings, conversationPanel:{kind:'agent'}, feishuReady:true,
      snapshot:{model:{fingerprint:'fixture'}, connection:{scopeGranted:[]},agent:{replySettings:settings}},
      call:async (name,args) => { calls.push([name,args]); return true; },
      notify(){}, openDocumentPermissions:() => calls.push('permissions'),
    });
    const f=mount(t,'AgentDialog',{},client);
    const html = await f.html();
    assert.match(html,/自动阅读云文档/);
    assert.match(html,/id="cloud-help"[^>]*>.*开启后.*回复或重点关注规则.*新消息.*飞书云文档链接.*按权限读取.*交给模型分析/s);
    assert.equal(/type="checkbox"[^>]*checked/.test(html),enabled);
    assert.equal(calls.length,0);
    f.ui.settings.cloudDocuments = !enabled;
    const updated = await f.html();
    if (!enabled) assert.match(updated, /涉及这些文档的回复仍需你确认。.*保存并选择权限/s);
    else assert.doesNotMatch(updated, /涉及这些文档的回复仍需你确认/);
    await f.ui.save();
    assert.deepEqual(calls[0],['agent.replies',{scope:'both',delivery:'auto',cloudDocuments:!enabled}]);
    assert.equal(calls[1],enabled ? undefined : 'permissions');
    assert.equal(client.conversationPanel,null);
  }
});

test('source details surface incomplete reads without executing document markup or displaying duplicate sources', async t => {
  const documents=[
    {url:'https://fixture.feishu.cn/docx/synthetic',title:'<img src=bad>',status:'read',characters:20},
    {url:'https://fixture.feishu.cn/wiki/synthetic',sameAs:1,status:'read'},
    {url:'https://fixture.feishu.cn/file/synthetic',status:'permission'},
  ];
  const html=await mount(t,'CloudSources',{documents}).html();
  assert.match(html,/2 份.*1 份未完整读取.*&lt;img src=bad&gt;.*20 字符.*无权访问/s);
  assert.doesNotMatch(html,/<img|\/wiki\/|<a /);
});
