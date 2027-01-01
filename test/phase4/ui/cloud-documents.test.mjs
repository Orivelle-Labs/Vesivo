import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as Vue from 'vue';
import { parse } from 'vue/compiler-sfc';
import { renderToString } from '@vue/server-renderer';
import { componentScript } from './component-script-fixture.mjs';
import { needsGlobalModelReview } from '../../../client/conversations.ts';
import { replyGrantIssue } from '../../../client/external-state.ts';

function mount(t, name, props = {}, client = {}) {
  client.busyFor = () => client.busy;
  const source = readFileSync(new URL('../../../client/components/' + name + '.vue', import.meta.url), 'utf8');
  const { descriptor, errors } = parse(source);
  assert.deepEqual(errors, []);
  const render = Vue.compile(descriptor.template.content);
  const Modal = { setup: (_props, { slots }) => () => Vue.h('div', slots.default?.()) };
  const ChoiceMenu = { setup: () => () => Vue.h('select') };
  const Toggle = { props: ['modelValue', 'label', 'disabled'], emits: ['update:modelValue'], setup: props => () => Vue.h('button', {
    role: 'switch', 'aria-label': props.label, 'aria-checked': props.modelValue, disabled: props.disabled,
  }) };
  const component = componentScript(descriptor, {
    vue: Vue, './Modal.vue':{default:Modal}, '../components/ChoiceMenu.vue':{default:ChoiceMenu}, './Toggle.vue':{default:Toggle},
    '../stores/client': {useClientStore: () => client}, '../model-state': {savedModelName: () => 'fixture'},
    '../conversations': {needsGlobalModelReview}, '../external-state': {replyGrantIssue},
  });
  const scope = Vue.effectScope();
  t.after(() => scope.stop());
  const ui = scope.run(() => component.setup(props, { expose() {} }));
  return { ui, html: () => renderToString(Vue.createSSRApp({ components: {Modal,ChoiceMenu,Toggle}, setup: () => ({...ui}), render })) };
}

test('agent dialog keeps delegation guidance specific to automatic delivery', async t => {
  const client = Vue.reactive({
    replies:{scope:'both',delivery:'review'}, conversationPanel:{kind:'agent'},
    snapshot:{connection:{scopeGranted:[]},agent:{replySettings:{},broadcastNeedsDecision:true}},
  });
  const f=mount(t,'AgentDialog',{},client);
  assert.doesNotMatch(await f.html(), /仅提到昵称|委托的首条消息|后续追问也将逐条确认/);
  f.ui.settings.delivery='auto';
  assert.match(await f.html(), /@所有人的消息会留在「待处理」.*已确认范围内的常规追问可自动发送/s);
  f.ui.settings.scope='mentioned';
  client.snapshot.agent.broadcastNeedsDecision=false;
  assert.doesNotMatch(await f.html(), /仅提到昵称|@所有人的消息会留在「待处理」/);
});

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
    assert.match(html,/id="cloud-help"[^>]*>.*开启后，青雀会从符合条件的新消息中识别飞书云文档链接，按权限读取内容并进行分析。/s);
    assert.match(html, new RegExp('role="switch"[^>]*aria-checked="'+enabled+'"[^>]*aria-describedby="cloud-help"'));
    assert.equal(calls.length,0);
    f.ui.settings.cloudDocuments = !enabled;
    const updated = await f.html();
    if (!enabled) assert.match(updated, /涉及这些文档的回复仍需你确认。.*保存并选择权限/s);
    else assert.doesNotMatch(updated, /涉及这些文档的回复仍需你确认/);
    assert.equal(calls.length,0);
    await f.ui.save();
    assert.deepEqual(calls[0],['agent.replies',{scope:'both',delivery:'auto',cloudDocuments:!enabled}]);
    assert.equal(calls[1],enabled ? undefined : 'permissions');
    assert.equal(client.conversationPanel,null);
  }
});

test('enabling automatic text or changing its scope requires the grant, but returning to review does not', async t=>{
  for (const delivery of ['review','auto']) {
    const settings={scope:'both',delivery}, calls=[];
    const client=Vue.reactive({
      replies:settings,conversationPanel:{kind:'agent'},feishuReady:true,
      snapshot:{model:{fingerprint:'fixture'},connection:{grantedCapabilities:[],sendAvailable:true},agent:{replySettings:settings}},
      call:async (name,args)=>{calls.push([name,args]);},
    });
    const f=mount(t,'AgentDialog',{},client);
    Object.assign(f.ui.settings,{delivery:'auto',scope:'direct'});
    assert.match(await f.html(),/补充发送权限.*type="submit"[^>]*disabled/s);
    await f.ui.save();
    assert.deepEqual(calls,[]);
    f.ui.settings.delivery='review';
    await f.ui.save();
    assert.deepEqual(calls,[['agent.replies',{scope:'direct',delivery:'review'}]]);
    Object.assign(client.snapshot.connection,{grantedCapabilities:['reply'],sendAvailable:false});
    f.ui.settings.delivery='auto';
    assert.doesNotMatch(await f.html(),/补充发送权限|type="submit"[^>]*disabled/);
    await f.ui.save();
    assert.deepEqual(calls[1],['agent.replies',{scope:'direct',delivery:'auto'}]);
  }
});

test('automatic delivery explains missing reaction access without making it a setting', async t => {
  const client=Vue.reactive({
    replies:{scope:'both',delivery:'auto'}, conversationPanel:{kind:'agent'},
    missingFeishuPermissions:{reactions:true},
    snapshot:{model:{fingerprint:'fixture'},connection:{scopeGranted:[]},agent:{replySettings:{}}},
  });
  const f=mount(t,'AgentDialog',{},client);
  assert.match(await f.html(), /补充表情回应权限后，才能自动发送/);
  assert.match(await f.html(), /表情回应始终等你确认/);
  assert.doesNotMatch(await f.html(), /aria-label="[^"]*表情回应|im:message/);
  client.missingFeishuPermissions.reactions=false;
  assert.doesNotMatch(await f.html(), /补充表情回应权限/);
  assert.match(await f.html(), /已有草稿和表情回应仍需确认/);
  client.conversationPanel={kind:'drafts'};
  const start=mount(t,'AgentDialog',{},client);
  assert.match(start.ui.description.value, /你的表情回应/);
  assert.match(start.ui.description.value, /文字回复将按范围自动发送。表情回应始终等你确认/);
  client.missingFeishuPermissions.reactions=true;
  assert.match(start.ui.description.value, /补充表情回应权限后，才能自动发送/);
  assert.doesNotMatch(start.ui.description.value, /文字回复将按范围自动发送/);
  assert.match(start.ui.description.value, /表情回应始终等你确认/);
});

test('renewing model consent does not promise automatic text delivery without reply access', async t => {
  const profile='vesivo-owned-v1',grant={scope:'global',automatic:true,grantId:'g',decision:'allowed'};
  const client=Vue.reactive({
    replies:{scope:'both',delivery:'auto'},conversationPanel:{kind:'review-model'},globalRead:grant,
    feishuReady:true,canRunAgent:true,missingFeishuPermissions:{reactions:false},
    snapshot:{runtime:{externalProfile:{profile,state:'ready'}},readGrants:[grant],
      connection:{profile,independentStorageAccepted:true,identityState:'verified',readReady:true,grantedCapabilities:[]},
      model:{protocol:'openai-responses',ready:true,fingerprint:'fixture'},agent:{enabled:true,replySettings:{},
        defaultPolicy:{draftOnly:true,enabled:true,readGrantId:'g',version:1}}},
  });
  const form=mount(t,'AgentDialog',{},client);
  const html=await form.html();
  assert.match(html,/补充发送权限/);
  assert.doesNotMatch(html,/按原范围自动发送/);
  client.snapshot.connection.grantedCapabilities=['reply'];
  assert.match(await form.html(),/后续新来信按原范围自动发送文字回复/);
});

test('cloud reading cannot be enabled without a model but can still be turned off unless busy', async t => {
  const client = Vue.reactive({
    replies:{scope:'both',delivery:'review'}, conversationPanel:{kind:'agent'}, busy:false,
    snapshot:{connection:{scopeGranted:[]},agent:{replySettings:{}}},
  });
  const f=mount(t,'AgentDialog',{},client);
  assert.match(await f.html(), /role="switch"[^>]*disabled.*请先连接模型。/s);
  f.ui.settings.cloudDocuments = true;
  assert.doesNotMatch(await f.html(), /role="switch"[^>]*disabled/);
  client.busy = true;
  assert.match(await f.html(), /role="switch"[^>]*disabled/);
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
