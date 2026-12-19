import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { parse, compileScript } from 'vue/compiler-sfc';
import { createSSRApp,h } from 'vue';
import * as vue from 'vue';
import { renderToString } from 'vue/server-renderer';
import ts from 'typescript';

const read = file => readFileSync(new URL('../../../client/'+file,import.meta.url),'utf8');
test('settings render updates, appearance, model and data actions, even with a legacy snapshot',async()=>{
  const {descriptor,errors}=parse(read('pages/SettingsPage.vue'));
  assert.deepEqual(errors,[]);
  const script=compileScript(descriptor,{id:'settings',inlineTemplate:true});
  const code=ts.transpileModule(script.content,{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}}).outputText;
  const client={snapshot:{agent:{budget:{maxModelCalls:1}},connection:{},preferences:{appearance:'system'},data:{messageCount:42}}};
  const Stub=()=>null;
  const modules={vue,'vue-router':{RouterLink:Stub},'../stores/client':{useClientStore:()=>client},
    '../stores/updates':{useUpdates:()=>({ready:false,offered:false})},
    '../components/ModelSettings.vue':{default:()=>h('span','模型连接')}};
  for (const name of ['ChoiceMenu','Icon','Toggle','Modal','OperationsDialog']) modules['../components/'+name+'.vue']={default:Stub};
  const mod={exports:{}};
  new Function('require','module','exports',code)(name=>{assert.ok(Object.hasOwn(modules,name),name);return modules[name]},mod,mod.exports);
  const html=await renderToString(createSSRApp(mod.exports.default));
  assert.match(html,/检查更新/);
  assert.match(html,/模型连接.*通用.*外观.*>数据<.*管理数据.*42.*操作账本/s);
  assert.doesNotMatch(html,/删除本机正文|清除配置|彻底清除/);
  assert.doesNotMatch(html,/关于 Vesivo|使用与恢复|平台连接|退出 Vesivo|后台运行|默认预算|<aside/);
  assert.doesNotMatch(read('components/PolicyDialog.vue'),/BudgetFields|预算|budget/);
  assert.match(read('components/ConnectionDialog.vue'),/确认断开[\s\S]+断开连接/);
});
