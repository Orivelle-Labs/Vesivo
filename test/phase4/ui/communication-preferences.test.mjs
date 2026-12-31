import test from 'node:test';
import assert from 'node:assert/strict';
import { addressChoices, communicationChange, communicationSample, contactLabels, contactMatches, contactSummary, contactTitles,
  defaultProfile, editableContact, familiarity, profileIssue, roles, scenes, styles, validAddress } from '../../../client/communication.ts';
import { taskLists } from '../../../client/tasks.ts';
import { blocks, operationFor } from '../../../client/operations.ts';
import { recoverMutation } from '../../../client/revision.ts';

const profile=defaultProfile();
const base={chatId:'oc_a',chatType:'p2p',selected:true,selectable:true,paused:false,decision:'allowed',name:'张三'};

test('local samples use complete literal salutations once, continue the subject and never infer a name from a role',()=>{
  assert.deepEqual(communicationSample(profile,'跟进进度'),
    ['上次会上说的登录问题，后来解决了吗？','还没，在等测试环境。','那环境大概什么时候能好？']);
  assert.equal(communicationSample({...profile,role:'直属上级',alias:'领导'},'请假')[0],'领导，我后天想请一天假，您看可以吗？');
  assert.equal(communicationSample({...profile,role:'老板',pron:'你'},'请假')[0],'我后天想请一天假，你看可以吗？');
  assert.match(communicationSample({...profile,alias:'王女士',role:'客户'},'跟进进度')[0],/^王女士，.*您/);
  assert.match(communicationSample({...profile,alias:'张三哥',role:'同事'},'跟进进度')[0],/^张三哥，上次会上/);
  assert.match(communicationSample({...profile,pron:'您',role:'同事'},'协调时间')[0],/您/);
  for (const {value:role} of roles) for (const {value:style} of styles)
    for (const {value:familiar} of familiarity) for (const {value:scene} of scenes) {
      const data={...profile,role,style,familiar};
      const blank=communicationSample(data,scene);
      assert.equal(blank.length,3);
      assert.doesNotMatch(blank[0],/^(?:[，,]|你好|您好|领导|老板|张三|未设置|同事|客户|老师)/);
      assert.deepEqual(communicationSample({...data,alias:'三哥',never:true},scene),blank);
      assert.deepEqual(communicationSample({...data,alias:' 三哥 '},scene),['三哥，'+blank[0],...blank.slice(1)]);
    }
});

test('manual suggestions support surname, given name and full name, with no inferred default for non-name labels',()=>{
  const suggestions=addressChoices('张三');
  for (const choice of ['张哥','张姐','三哥','三姐','张三哥','张先生','张女士','张小姐','张老师','张经理','领导','兄弟'])
    assert.ok(suggestions.includes(choice));
  assert.equal(addressChoices('欧阳林').includes('欧阳老师'),true);
  assert.equal(addressChoices('王晓丽（客户）').includes('王女士'),true);
  assert.deepEqual(addressChoices('Alex Wang'),addressChoices('未命名会话'));
  assert.equal(new Set(addressChoices('杨杨')).size,addressChoices('杨杨').length);
  assert.equal(defaultProfile().alias,'');
});

test('address and custom relationship validation stays distinct from freeform style guidance',()=>{
  for (const value of ["O'Neil", '陈·王老师','老李','夏洛特-王','Ali 2','小林姐','张'.repeat(18)])
    assert.equal(validAddress(value),true,value);
  for (const value of ['',',','，','王老师，您好','。','张'.repeat(19),'。张三','张\n三','@All','张\u202e三','·'])
    assert.equal(validAddress(value),false,value);
  assert.ok(profileIssue({...profile,role:'自定义',customrole:' '}));
  assert.ok(profileIssue({...profile,extra:'x\u200fy'}));
  assert.ok(profileIssue({...profile,extra:'a'.repeat(121)}));
  assert.equal(profileIssue({...profile,role:'自定义',customrole:'项目导师',extra:'少用客套话，有事直说'}),'');
});

test('the write contains exactly the opened chat version, trimmed profile or changed opaque member keys',()=>{
  const binding={chatId:base.chatId,version:'version'};
  assert.equal(communicationChange({...binding,profile},{...profile,customrole:'隐藏的关系'},[]),undefined);
  const draft={...profile,alias:' 张先生 ',role:'自定义',customrole:' 项目导师 ',extra:' 少用问候 '};
  assert.deepEqual(communicationChange({...binding,profile},draft,[]),
    {...binding,profile:{...draft,alias:'张先生',customrole:'项目导师',extra:'少用问候'}});
  assert.deepEqual(communicationChange({...binding,profile},{...profile,alias:'张先生',never:true},[]),
    {...binding,profile:{...profile,never:true}});
  const members=[{key:'key-one',name:'重名',alias:''},{key:'key-two',name:'重名',alias:'小明'},{key:'key-three',name:'林',alias:'林工'}];
  assert.equal(communicationChange({...binding,members},draft,members),undefined);
  const changes=communicationChange({...binding,members},draft,[
    {...members[1],alias:''},{...members[0],alias:' 王工 '},members[2],{key:'unknown',name:'重名',alias:'别的群'}]);
  assert.deepEqual(changes,{...binding,members:[{key:'key-two',alias:''},{key:'key-one',alias:'王工'}]});
  assert.deepEqual(communicationChange({...binding,members},draft,members.map(m=>({...m,alias:''}))),
    {...binding,clearMembers:true});
});

test('directory and task matching use confirmed labels locally, without replacing names or using private names in group search',()=>{
  const leader={...base,communication:{alias:'领导',role:'直属上级',style:'委婉沟通'}};
  const titles=contactTitles([leader,{...base,chatId:'oc_b'},{...base,chatId:'oc_g',chatType:'group'}]);
  assert.notEqual(titles.get('oc_a'),titles.get('oc_b'));
  assert.equal(titles.get('oc_g'),'张三');
  for (const keyword of ['张三','领导','上级']) assert.equal(contactMatches(leader,keyword),true);
  assert.equal(contactMatches({...leader,chatType:'group'},'领导'),false);
  const group={...leader,chatType:'group',name:'项目 ＡＩ　临时   协调群'};
  for (const query of ['ai临时','ＡＩ 协调','项目    协调群','临时协调']) assert.equal(contactMatches(group,query),true);
  assert.equal(contactMatches(group,'项目 领导'),false);
  assert.equal(contactMatches({...leader,communication:{alias:'领导',never:true}},'领导'),false);
  assert.equal(contactSummary(leader),'称呼「领导」 · 委婉沟通');
  assert.doesNotMatch(contactSummary({...leader,chatType:'group'}),/领导|上级|委婉/);
  assert.doesNotMatch(contactSummary(base),/张三/);
  const items=taskLists([{taskId:'task',chatId:leader.chatId,status:'queued',title:'请假'}],
    new Map([[leader.chatId,leader.name]]),new Set(),'上级',new Map([[leader.chatId,contactLabels(leader)]]));
  assert.equal(items.todo[0].room,'张三');
  for (const change of [{paused:true},{selected:false},{selectable:false},{expiresAtMs:3},{decision:'revoked'}])
    assert.equal(editableContact({...base,...change},3),false);
  assert.equal(editableContact(base,3),true);
});

test('a pending change keeps no label or proof, reserves the recipient and retries only an unchanged live form',async()=>{
  const request={method:'communication.save',params:{chatId:base.chatId,version:'v',profile:{...profile,alias:'三哥'}}};
  const before={connection:{},communicationAvailable:true,data:{bodyCount:2},runtime:{},chats:[base],agent:{policies:[]}};
  const active=operationFor(request,before);
  assert.deepEqual(active,{method:request.method,area:'policies',chatId:base.chatId});
  assert.ok(blocks(active,'chat',{chatId:base.chatId}));
  assert.equal(blocks(active,'chat',{chatId:'unrelated'}),false);
  const review=operationFor({method:'communication.resolve',params:{action:'confirm',id:'id',alias:'三哥'}},before,base.chatId);
  assert.deepEqual(review,{method:'communication.resolve',area:'memory',chatId:base.chatId});
  assert.ok(blocks(review,'chat',{chatId:base.chatId}));
  assert.ok(blocks(active,'memory',review));
  const check=(latest,stillEditing=true,retried=false)=>recoverMutation(request,before,latest,{stillEditing:()=>stillEditing},retried);
  assert.equal(await check({...before,revision:5}),'retry');
  assert.equal(await check(before,false),undefined);
  assert.equal(await check(before,true,true),undefined);
  for (const change of [{communicationAvailable:false},{data:{bodyCount:1}},{chats:[{...base,communication:{alias:'张经理'}}]}])
    assert.equal(await check({...before,...change}),undefined);
});
