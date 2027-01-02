import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { parse, compileScript } from 'vue/compiler-sfc';
import * as vue from 'vue';
import { renderToString } from 'vue/server-renderer';
import ts from 'typescript';

const read = file => readFileSync(new URL('../../../client/'+file,import.meta.url),'utf8');
function compile(file,modules) {
  const {descriptor,errors}=parse(read(file));
  assert.deepEqual(errors,[]);
  const script=compileScript(descriptor,{id:'settings',inlineTemplate:true});
  const code=ts.transpileModule(script.content,{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}}).outputText;
  const mod={exports:{}};
  new Function('require','module','exports',code)(name=>{assert.ok(Object.hasOwn(modules,name),name);return modules[name]},mod,mod.exports);
  return mod.exports.default;
}
test('a legacy settings snapshot still shows its data and update status without exposing destructive actions',async()=>{
  const client={busy:false,busyFor:()=>false,snapshot:{agent:{budget:{maxModelCalls:1}},connection:{},preferences:{appearance:'system'},data:{messageCount:42}}};
  const Stub=()=>null;
  const shared={vue,'../stores/client':{useClientStore:()=>client}};
  const panel=compile('components/UpdatePanel.vue',{...shared,'./Toggle.vue':{default:Stub},'./Modal.vue':{default:Stub},
    '../stores/updates':{useUpdates:()=>({status:'current',version:'v1.0.0',automatic:true,ready:false,offered:false})}});
  const modules={...shared,'../components/UpdatePanel.vue':{default:panel}};
  for (const name of ['ChoiceMenu','DialogHeader','Icon','Toggle','Modal','ModelSettings']) modules['../components/'+name+'.vue']={default:Stub};
  const html=await renderToString(vue.createSSRApp(compile('pages/SettingsPage.vue',modules)));
  assert.match(html,/当前版本 v1\.0\.0/);
  assert.match(html,/管理数据/);
  assert.match(html,/>42</);
  assert.match(html,/待核对结果/);
  assert.doesNotMatch(html,/删除本机正文|清除配置|彻底清除/);
  assert.match(read('components/ConnectionDialog.vue'),/确认断开[\s\S]+断开连接/);
});
