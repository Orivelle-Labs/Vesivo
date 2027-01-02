// The compatibility archive stays byte-for-byte tied to the adopted baseline.
// Run in a full checkout. No API, release, network or account access.
import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT, hash } from '../phase4/integrity.mjs';
import { AGENT_TOOL_NAMES } from '../../shared/agent.ts';

const git=(...args)=>execFileSync('git',args,{cwd:ROOT,encoding:'utf8'}).trimEnd();
const read=name=>readFileSync(join(ROOT,name),'utf8');
const show=(ref,name)=>git('show',ref+':'+name);
const stable='15aeb373d7bb4ab39020ae0725fcdb89425a4500';
const baseline='6841d0f36b2f970dd368edea84c5d41e227f8573';
const tableNames=text=>[...new Set([...text.matchAll(/CREATE TABLE (?:IF NOT EXISTS )?(\w+)/gi)].map(m=>m[1]))].sort();
const minus=(a,b)=>a.filter(v=>!b.includes(v));
const core='crates/vesivo-core/src/',worker='crates/vesivo-worker/src/';
const groups=[
  ['协议','contracts.js client/schema.mjs','lib.rs request.rs contract.json','regression::'],
  ['进程','client/worker.mjs client/native-credentials.mjs client/native-model.mjs','@main.rs ^worker.rs ^external_runtime.rs','worker::tests, transition_tests'],
  ['存储','client/database.mjs state/store.js agent/database.mjs','storage.rs inbox/store.rs inbox/accounts.rs inbox/retention.rs inbox/data/counts.rs agent/storage.rs agent/retention.rs ^data_directory.rs ^takeover.rs ^update_cleanup.rs','takeover::tests, regression::, storage::owner_tests, inbox::tests::accounts, inbox::tests::retention, inbox::tests::counts, agent::tests::history_compatibility, updates::install::cleanup::tests'],
  ['CLI','cli/adapter.js cli/agent-adapter.mjs','@adapter.rs @adapter/build.rs @adapter/parse.rs','adapter::tests'],
  ['连接','client/connection.mjs client/provisioning.mjs','feishu/connection.rs feishu/preparation.rs','feishu::tests'],
  ['客户端','client/service.mjs','service.rs request.rs inbox/chats.rs inbox/grants.rs inbox/data.rs inbox/data/topics.rs inbox/data/visible.sql inbox/data/directory.sql inbox/data/thread.sql','regression::, inbox::tests, inbox::tests::topic_pages'],
  ['收信','client/inbox.mjs messages/poller.js','inbox/monitor.rs inbox/poll.rs inbox/poll/threads.rs inbox/mention_settings.rs inbox/poll/mentions.rs inbox/display.rs inbox/paragraphs.rs topic.rs','inbox::tests'],
  ['动作','messages/send-service.js client/agent-tools.mjs','inbox/send.rs feishu/tools.rs feishu/calendar.rs','feishu::tests, inbox::tests, agent::tests'],
  ['任务','agent/schema.mjs agent/runtime.mjs','agent/schema.rs agent/catalog.rs agent/tools.json agent/task_kind.rs agent/limits.rs agent/requests.rs agent/local_tasks.rs agent/completed_tasks.rs agent/scheduler.rs agent/scheduler/task.rs agent/scheduler/turns.rs agent/scheduler/maintenance.rs agent/scheduler/snapshot.rs agent/scheduler/recovery.rs agent/execution.rs agent/approvals.rs agent/inference.rs agent/extraction.rs agent/delegation.rs agent/delegation/actions.rs agent/delegation/planning.rs agent/delegation/progress.rs agent/delegation/delivery.rs agent/delegation/discovery.rs agent/delegation/feedback.rs','agent::tests, agent::catalog::tests, agent::schema::tests, agent::task_kind::tests, agent_model::tests'],
  ['回复','agent/commitments.mjs agent/reply.mjs','agent/reply.rs agent/context.rs agent/context/conversation.rs agent/context/memory.rs agent/context/draft.rs agent/context/task.rs agent/prompts.rs agent/image_batches.rs agent/inbox_queue.rs agent/owner_decision.rs agent/owner_facts.rs agent/human_handling.rs','agent::tests'],
  ['学习','agent/learning.mjs','learning.rs learning/batches.rs learning/conversation.rs learning/knowledge.rs learning/handling.rs learning/events.rs learning/images.rs learning/experience.rs learning/review.rs learning/dedup.rs agent/learning_jobs.rs agent/memory_migration.rs agent/organization.rs agent/organization/model.rs agent/organization/jobs.rs ^worker/organization.rs','agent::tests::learning_tests, agent::organization, worker::organization::tests, worker::model_tests, agent::tests'],
  ['群关注','agent/focus.mjs','focus.rs ^focus_notification.rs','agent::tests::focus_tests, agent::tests'],
].map(([name,old,implementation,tests])=>({name,old:old.split(' ').map(n=>'src/'+n),
  implementation:implementation.split(' ').map(x=>x.startsWith('@')?worker+x.slice(1):x.startsWith('^')?'src-tauri/src/'+x.slice(1):core+x),tests}));
async function inventory(commit){
  const {reviewedSources:modules,externalTools}=JSON.parse(show(commit,'config/phase3-assets.json'));
  const schema=await import('data:text/javascript;base64,'+Buffer.from(show(commit,'src/client/schema.mjs')).toString('base64'));
  const {FIELDS,INTERNAL,READ_ONLY}=schema;
  const tables=tableNames(modules.map(m=>show(commit,m)).join('\n'));
  const contract={fields:FIELDS,internal:[...INTERNAL],readOnly:[...READ_ONLY]};
  return {commit,modules,externalTools,tables,contract,methods:Object.keys(FIELDS),publicCount:Object.keys(FIELDS).length-INTERNAL.size};
}
const a=await inventory(stable),b=await inventory(baseline);
assert.equal(git('rev-parse','v1.0.0^{commit}'),stable);
assert.deepEqual([b.modules.length,b.publicCount,b.contract.internal.length,b.tables.length],[23,52,7,32]);
assert.deepEqual(groups.flatMap(x=>x.old).sort(),[...b.modules].sort());
// Keep the sealed JS contract exact and enumerate Rust-only changes separately.
const rustFields={...b.contract.fields,
  'runtime.cancelUpdate':['prepareId'],
  'diagnostics.list':[], 'diagnostics.configure':['version','enabled','days'],
  'diagnostics.clear':['version','confirm'],'diagnostics.export':['id','confirm'],
  'connection.start':[...b.contract.fields['connection.start'],'requireDpop'],
  'preferences.save':[...b.contract.fields['preferences.save'],'closeBehavior'],
  'reading.run':[...b.contract.fields['reading.run'],'restoreMessageId'],
  'reading.mentions':['enabled'],
  'data.messages':[...b.contract.fields['data.messages'],'summary','threadId','query','hitIndex','anchorMessageId'],
  'data.topics':['chatId','filter','query','offset','limit','threadId'],
  'data.resetCounts':['confirm'],
  'agent.learnNow':[...b.contract.fields['agent.learnNow'],'selection'],
  'agent.learning':[...b.contract.fields['agent.learning'],'weekly','weeklyHour','includeImages'],
  'agent.replies':[...b.contract.fields['agent.replies'],'cloudDocuments'],
  'agent.focusSave':['chatId','until','instruction','role','notify','link','modelFingerprint'],
  'agent.takeover':[...b.contract.fields['agent.takeover'],'draft'],
  'approvals.decide':[...b.contract.fields['approvals.decide'],'instruction'],
  'memory.list':[...b.contract.fields['memory.list'],'memoryId'],
  'communication.get':['chatId'],'communication.save':['chatId','version','profile','members','clearMembers'],
  'communication.suggestions':[],'communication.resolve':['action','id','alias','changeId'],
  'memory.organize':['modelFingerprint','memoryVersion'],
  'memory.resolve':['action','groupId','text','memoryId','changeId'],
  'memory.manage':[...b.contract.fields['memory.manage'],'scope','allowedChatIds','memoryVersion'],
  'memory.save':['memoryId','chatId','text','category','expiresAtMs','allowedChatIds','scope'],
  'tasks.local':['action','taskId','version','title','note','dueAtMs','dueDay','entries','changeId'],
  'tasks.deleteCompleted':['workVersion','taskIds','selection','selectionDigest'],
  'tasks.delegate':['action','instruction','chatId','messageId','focusItemId','sourceTaskId','suggestionId','taskId','version','text','note'],
  'chats.markRead':['chatId','activityId'],'tasks.handled':['action','chatId','changeId']};
const rustReads=[...b.contract.readOnly,'communication.get','communication.suggestions'];
rustReads.splice(1,0,'diagnostics.list','diagnostics.export');
rustReads.splice(rustReads.indexOf('data.messages')+1,0,'data.topics');
assert.deepEqual({...b.contract,internal:[...b.contract.internal,'runtime.cancelUpdate'],readOnly:rustReads,fields:rustFields},JSON.parse(read(core+'contract.json')));
for(const path of [...b.modules,'config/phase3-assets.json']) {
  const bytes=execFileSync('git',['show',baseline+':'+path],{cwd:ROOT});
  assert.equal(hash(readFileSync(join(ROOT,path))),hash(bytes),path);
}
for(const g of groups)for(const path of g.implementation)assert(read(path).length>0);
const code=readdirSync(join(ROOT,core),{recursive:true}).filter(p=>/\.(rs|sql)$/.test(p)&&!p.includes('tests')&&!p.includes('regression')).map(p=>read(core+p)).join('\n');
const currentTables=[...b.tables,'inbox_unread','inbox_traffic','message_quotes','data_counters'].sort();
assert.deepEqual(tableNames(code),currentTables);
for(const m of Object.keys(rustFields))assert(code.includes('"'+m+'"'),m);
for(const m of minus(a.methods,b.methods))assert(!code.includes('"'+m+'"'),m);
const legacyAgent=await import('data:text/javascript;base64,'+Buffer.from(show(baseline,'src/agent/schema.mjs')).toString('base64'));
// The assistant can propose knowledge only. It no longer chooses a legacy
// fact/relationship kind, or a personal preference on the owner's behalf.
const tools=structuredClone(legacyAgent.TOOLS);
const search=tools.find(t=>t.name==='memory_search');
assert.equal(search.description,'Search relevant non-expired local memory permitted for this account and conversation.');
search.description='Search confirmed memories permitted in this account and conversation. Each result has category knowledge (facts and procedures) or preference (owner preferences). Neither grants authority.';
const remember=tools.find(t=>t.name==='memory_remember').parameters;
assert.deepEqual(remember.properties.kind,{type:'string',enum:['fact','relationship']});
delete remember.properties.kind;
remember.required=remember.required.filter(field=>field!=='kind');
// Keep the model projection and ordered fields byte-compatible. Private actions
// and readbacks are deliberately absent from the sealed provider contract.
const catalog=JSON.parse(read(core+'agent/tools.json'));
const modelTools=Object.entries(catalog.model);
const internalTools=Object.entries(catalog.internal);
const allTools=[...modelTools,...internalTools];
const projected=modelTools.map(([name,{description,parameters}])=>({name,description,parameters}));
assert.deepEqual(projected,tools);
assert.equal(JSON.stringify(projected),JSON.stringify(tools));
assert.deepEqual(AGENT_TOOL_NAMES,legacyAgent.TOOL_NAMES);
assert.deepEqual(Object.keys(catalog.internal),['messages_react']);
assert.equal(catalog.internal.messages_react.action,'reply');
assert.deepEqual(catalog.internal.messages_react.parameters.required,['chatId','parentMessageId','emojiType']);
assert.deepEqual([...legacyAgent.EXTERNAL_TOOLS],b.externalTools);
assert.deepEqual(modelTools.filter(([,t])=>t.effect.startsWith('external_')).map(([name])=>name),b.externalTools);
assert.deepEqual(modelTools.filter(([,t])=>t.effect==='external_write').map(([name])=>name),[...legacyAgent.WRITE_TOOLS]);
assert.deepEqual(allTools.filter(([,t])=>t.effect==='local_read').map(([name])=>name),['memory_search']);
assert.deepEqual(Object.fromEntries(modelTools.filter(([,t])=>t.action!==null).map(([name,t])=>[name,t.action])),legacyAgent.TOOL_ACTION);
assert.deepEqual(Object.fromEntries(allTools.filter(([,t])=>t.readback).map(([name,t])=>[name,t.readback])),{
  messages_reply:'messages_reconcile',messages_react:'messages_react_reconcile',calendar_create:'calendar_reconcile'
});
const effects={local_read:'本机读取',local_write:'本机写入',external_read:'外部读取',external_write:'外部写入'};
for(const [name,t] of allTools){
  assert(code.includes('"'+name+'"'),name);
  assert.equal(t.module,name.split('_')[0],name);
  assert(Object.hasOwn(effects,t.effect),name);
  assert.equal(t.effect==='external_write',Object.hasOwn(t,'readback'),name);
  assert.equal(t.parameters.additionalProperties,false,name);
  assert.deepEqual(t.parameters.required,Object.keys(t.parameters.properties),name);
  assert(t.authorization && t.verification,name);
}
const archive=JSON.parse(read('config/transition-v4.json'));
assert.equal(archive.source,baseline);
for(const p of [...b.modules,'config/phase3-assets.json','config/cli-lock.json','config/runtime-lock.json'])assert.equal(archive.files[p],hash(readFileSync(join(ROOT,p))),p);
const rows=[];
const line=x=>rows.push(x);
const label=x=>'\x60'+x+'\x60';
line('# Vesivo 过渡版行为基线');
line('');
line('由 '+label('node tools/transition/inventory.mjs')+' 从两份 Git 对象、Rust 契约、源码与旧测试目录生成。方法检查覆盖空库准入、错误种类、版本和事件。业务测试按下表分组，映射本身不证明所有分支已等价。');
line('');
line('| 来源 | 提交 | 随包 JS | 普通方法 | 内部方法 | 业务表 |');
line('| --- | --- | ---: | ---: | ---: | ---: |');
for(const [name,v] of [['v1.0.0',a],['接管基线',b]])line('| '+[name,label(v.commit),v.modules.length,v.publicCount,v.contract.internal.length,v.tables.length].join(' | ')+' |');
line('');
for(const [field,desc] of [['modules','随包模块'],['methods','方法'],['tables','表']]) {
  for(const [l,r,what] of [[b,a,'增加'],[a,b,'移除']]) {
    const changed=minus(l[field],r[field]); if(changed.length)line('- '+what+desc+' '+changed.map(label).join('、'));
  }
}
const changes=a.methods.filter(m=>b.methods.includes(m)&&JSON.stringify(a.contract.fields[m])!==JSON.stringify(b.contract.fields[m]));
for(const key of changes)line('- '+label(key)+' 参数由 '+label(a.contract.fields[key].join(', '))+' 变更为 '+label(b.contract.fields[key].join(', ')));
line('');
line('## 模块与测试');
line('');
line('旧源码以 '+label('src/')+' 为根。Rust 路径以仓库为根。最后一列可用作 Cargo 测试过滤条件。');
line('');
line('| 业务 | 封存基线 | Rust 入口 | 测试 |');
line('| --- | --- | --- | --- |');
for(const g of groups)line('| '+[g.name,g.old.map(x=>label(x.slice(4))).join('<br>'),g.implementation.map(label).join('<br>'),g.tests.split(', ').map(label).join('<br>')].join(' | ')+' |');
const area=m=>/^connection\.|^documents\./.test(m)?4:/^reading\./.test(m)?6:/^agent\.focus/.test(m)?11:/^agent\.learn|^memory\./.test(m)?10:/^agent\.|^tasks\.|^approvals\./.test(m)?8:/^runtime\.|^native\./.test(m)?2:5;
line('');
line('## 请求、授权与契约');
line('');
line('| 方法 | 范围 | 业务入口 | 允许参数 |');
line('| --- | --- | --- | --- |');
for(const m of b.methods)line('| '+[label(m),b.contract.internal.includes(m)?'仅宿主':b.contract.readOnly.includes(m)?'只读':'写入需版本',groups[area(m)].name,b.contract.fields[m].map(label).join('、')||'无'].join(' | ')+' |');
line('');
line('更新准备只在内存中暂停调度。宿主用 '+label('runtime.cancelUpdate')+' 和原准备请求的 '+label('prepareId')+' 解除本次暂停，不改动用户的运行设置。');
line('当前 Rust 另提供 '+label('reading.mentions')+' 单独开关群聊专项收信，'+label('data.topics')+' 只读查询本群话题。'+label('data.messages')+' 允许按话题、搜索命中或草稿来源定位消息。');
line(label('communication.get')+' 和 '+label('communication.suggestions')+' 只读查看沟通偏好与称呼建议。'+label('communication.save')+' 和 '+label('communication.resolve')+' 按目标版本或建议依据写入，不授予发送权限。');
line('委托使用 '+label('tasks.delegate')+' 按动作校验字段、版本和确认，首条与新增对象的消息均须本人审阅。');
line(label('tasks.deleteCompleted')+' 只删除本人确认的已完成任务，按任务列表版本和所选编号整批核对。');
line(label('data.resetCounts')+' 要求当前版本与明确确认，仅重置当前账号的总数和本期新增，不删除消息、正文或发送记录，也不更改待核对状态。');
line('');
line('## 静态工具目录');
line('');
line('[目录](../../crates/vesivo-core/src/agent/tools.json)中的模型工具按声明顺序提供名称、描述和参数。原生层[独立核对工具白名单](../../src-tauri/src/agent_model.rs)，核心逐次检查身份、策略、权限、额度和参数。表中的动作指策略项，例外仍需单次审批。');
line('表情仅由核心提出逐条审批。外部写入的核验命令仅用于回读原操作，模型不能调用。回复话题由核心按原消息绑定。');
line('');
line('| 模块 | 工具和参数 | 模型可见 | 副作用 | 授权要求 | 核验方式 |');
line('| --- | --- | --- | --- | --- | --- |');
for(const [name,t] of allTools){
  const parameters=t.parameters.required.map(label).join('、');
  const action=t.action ? label(t.action)+'<br>' : '';
  const receipt=t.readback ? '<br>'+label(t.readback) : '';
  line('| '+[label(t.module),label(name)+'<br>'+parameters,Object.hasOwn(catalog.model,name)?'是':'否',effects[t.effect],action+t.authorization,t.verification+receipt].join(' | ')+' |');
}
line('');
line('## 宿主请求与窗口');
line('');
const nativeGroups=[
  ['API 与路由','model.save model.saveChatGPT model.delete model.test model.list','model::tests、agent_model::tests、worker::model_tests'],
  ['登录','model.login.start model.login.status model.login.open model.login.cancel','model_login::tests、lifecycle::tests'],
  ['更新','update.check update.download update.cancel update.install update.openNotes','updates::tests、updates::handoff::、updates::install::、takeover::tests'],
];
const native=read('src-tauri/src/protocol.rs').split('pub fn validate_request(')[1].split('#[cfg(test)]')[0];
const methods=[...new Set([...native.matchAll(/"((?:model|update)\.[\w.]+)"/g)].map(x=>x[1]))].sort();
assert.deepEqual(methods,nativeGroups.flatMap(([,m])=>m.split(' ')).sort());
assert(!methods.some(m=>b.methods.includes(m)));
line('以下 '+methods.length+' 个请求由原生入口处理，另计于工作进程方法之外。来源为 [IPC 校验](../../src-tauri/src/protocol.rs)和[宿主分派](../../src-tauri/src/lib.rs)。');
line('');
line('| 范围 | 原生请求 | 回归入口 |');
line('| --- | --- | --- |');
for(const [name,m,checks] of nativeGroups)line('| '+[name,m.split(' ').map(label).join('、'),checks.split('、').map(label).join('、')].join(' | ')+' |');
line('');
line('跳版拦截发生在业务启动前。单独的 '+label('vesivo_transition')+' 只允许打开固定过渡版说明或退出。窗口、状态栏、电源和群关注通知分别由 '+label('lifecycle::tests')+' 和 '+label('focus_notification::tests')+' 检查。手动覆盖与界面检查见[工程演练](rust-transition.md)。');
line('');
line('## 数据与重启');
line('');
const msg=tableNames(read(core+'inbox/messages.sql'));
line('- '+label('messages.sqlite')+' 的 '+msg.length+' 张业务表为 '+msg.map(label).join('、'));
line('- '+label('client.sqlite')+' 的 '+(currentTables.length-msg.length)+' 张业务表为 '+minus(currentTables,msg).map(label).join('、'));
line('- '+label('native.sqlite')+' 由原生层持有，模型凭据仅记录引用。接管标记存放于 '+label('client.sqlite.settings.takeover.v1')+'。');
line('- 只读操作重启后可重新取数。中断写请求保留旧操作标识并进入核验，禁止自动重发。审批和权限重新检查后才能放行。');
line('');
line('## 旧用例到回归入口');
line('');
line('下表按封存时的 JavaScript 测试文件列出对应的 Rust、界面或封包检查。已下线的操作改测旧请求被拒绝。逐个 JS 参数组合仍以原套件结果为准。');
line('');
line('| 原测试文件 | 对应检查 |');
line('| --- | --- |');
for (const p of git('ls-tree','-r','--name-only',baseline,'test').split('\n').filter(p=>/\.test\.m?js$/.test(p))){
 if(p==='test/phase4/ui/local-api-credential-check.test.mjs'){
   line('| '+label(p)+' | 设置页回归见 [model-settings.test.mjs](../../test/phase4/ui/model-settings.test.mjs)，旧操作拒绝测试见 '+label('protocol::tests')+' |');
   continue;
 }
 const g=/\/ui\//.test(p)?'保留 Vue 回归':/github/.test(p)?'updates::tests + 保留发布预演':/release|acceptance|bundle|asset-manifest/.test(p)?'保留封包与验收检查':/upgrade|startup|database/.test(p)?groups[2].tests:/focus/.test(p)?groups[11].tests:/native-model|credential|worker|owned-runtime/.test(p)?groups[1].tests:/agent-tools|calendar|wiki|send|freebusy/.test(p)?groups[7].tests:/adapter|cli\//.test(p)?groups[3].tests:/preparation|onboarding|connection|reauthorization|provisioning/.test(p)?groups[4].tests:/poller|state\/|permission/.test(p)?groups[6].tests:/client-service|main-boundaries/.test(p)?groups[5].tests:/codex|diagnostic|http-rejection/.test(p)?'原生模型与原有诊断套件':groups[8].tests;
 line('| '+label(p)+' | '+g+' |');
}
console.log(rows.join('\n'));
