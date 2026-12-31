import type { Chat, CommunicationDetails, CommunicationMember, CommunicationProfile, MethodMap } from '../shared/ipc';

const options = (labels:string[]) => labels.map(label=>({label,value:label}));
export const roles = options(['未设置','老板','直属上级','其他上级','同事','直属下属','其他下属','客户','供应商','合作伙伴','服务方','家人','亲戚','朋友','同学','师长','普通联系人','自定义']);
export const familiarity = options(['未设置','不熟悉','一般','比较熟悉','非常熟悉']);
export const styles = options(['跟随我的习惯','正式礼貌','自然随和','亲切熟络','简洁直接','委婉沟通']);
export const scenes = options(['跟进进度','请假','协调时间']);
export const defaultProfile = (): CommunicationProfile => ({
  alias:'', never:false, pron:'自然', role:'未设置', familiar:'未设置', style:'跟随我的习惯', extra:'', customrole:'',
});

export function editableContact(chat:Chat | null | undefined, now:number) {
  return !!chat?.selected && chat.selectable && !chat.paused && chat.decision==='allowed'
    && (chat.expiresAtMs==null || chat.expiresAtMs>now);
}

// Search labels are local to the owner's directory. A group never inherits
// a member's private label, even when both happen to have the same name.
export function contactLabels(chat:Chat) {
  const c=chat.chatType==='p2p' && chat.communication;
  return c ? [c.never?'':c.alias,c.role].filter(Boolean).join(' · ') : '';
}

export function contactMatches(chat:Chat | undefined, keyword:string) {
  // A pasted group name may contain full-width Latin characters and spaces.
  // Match fragments locally without exposing members' names or private labels.
  if (chat?.chatType==='group' && keyword) {
    const name=chat.name.normalize('NFKC').toLocaleLowerCase().replace(/\s+/gu,'');
    return keyword.normalize('NFKC').toLocaleLowerCase().split(/\s+/u).every(part=>name.includes(part));
  }
  return !keyword || !!chat && (chat.name.toLocaleLowerCase().includes(keyword)
    || contactLabels(chat).toLocaleLowerCase().includes(keyword));
}

// Use the same short chat suffix as the task recipient picker. It is only
// for the owner's screen and must never be offered as a salutation.
export function contactTitles(chats:Chat[]) {
  const titles=new Map<string,string>();
  const seen=new Map<string,Chat>();
  const distinguish=(chat:Chat)=>titles.set(chat.chatId,chat.name+' · '+chat.chatId.slice(-6));
  for (const chat of chats) {
    const key=chat.chatType+'/'+chat.name;
    const other=seen.get(key);
    if (other) { distinguish(other); distinguish(chat); }
    else { seen.set(key,chat); titles.set(chat.chatId,chat.name); }
  }
  return titles;
}

export function contactSummary(chat:Chat) {
  if (chat.chatType==='group') return '仅使用本群设置的称呼';
  const c=chat.communication;
  const name=c?.never?'始终省略称呼':c?.alias?'称呼「'+c.alias+'」':'未设称呼，直接说事';
  return name+' · '+(c?.style || '跟随我的习惯');
}

// Literal choices only. No gender guess, automatic selection or silent name
// expansion. For a display name we cannot split, offer standalone titles.
export function addressChoices(displayName:string) {
  const name=displayName.trim().replace(/(?:（[^（）]+）|\([^()]+\))$/u,'').trim();
  const titles=['领导','老板','兄弟','哥','姐','先生','女士','小姐','老师','经理'];
  if (!/^\p{Script=Han}{2,4}$/u.test(name) || name==='未命名会话') return titles;
  const chars=Array.from(name);
  const split=/^(欧阳|司马|上官|诸葛|东方|皇甫|慕容|令狐|司徒|夏侯|南宫|尉迟)/u.test(name) && chars.length>2 ? 2 : 1;
  const surname=chars.slice(0,split).join(''), given=chars.slice(split).join('');
  return [...new Set([surname+'哥',surname+'姐',given+'哥',given+'姐',
    ...['先生','女士','小姐','老师','经理','总'].map(title=>surname+title),
    name+'哥',name+'姐','领导','老板','兄弟','老'+surname])];
}

export function validAddress(value:string) {
  return value.trim()===value && Array.from(value).length<=18 && /[\p{L}\p{N}]/u.test(value)
    && /^[\p{L}\p{N}\p{M} ·•.'’-]+$/u.test(value);
}

export function profileIssue(profile:CommunicationProfile) {
  const alias=profile.alias.trim();
  if (!profile.never && alias && !validAddress(alias)) return '称呼请用 18 字以内的称谓，不要加逗号或问候语。';
  if (profile.role==='自定义' && !validAddress(profile.customrole.trim())) return '请填写 18 字以内的自定义关系。';
  if (Array.from(profile.extra.trim()).length>120 || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(profile.extra.trim()))
    return '补充偏好请用 120 字以内的单行文字。';
  return '';
}

// Bind a write to the exact version that was opened. Only send changed group
// keys (including explicit clears), never display names or untouched members.
export function communicationChange(original:CommunicationDetails, profile:CommunicationProfile,
    members:CommunicationMember[]):MethodMap['communication.save'] | undefined {
  const {chatId,version}=original;
  if (original.profile) {
    const next={...profile,alias:profile.never?'':profile.alias.trim(),extra:profile.extra.trim(),
      customrole:profile.role==='自定义'?profile.customrole.trim():''};
    if ((Object.keys(next) as (keyof CommunicationProfile)[]).some(k=>next[k]!==original.profile![k]))
      return {chatId,version,profile:next};
    return;
  }
  const previous=new Map(original.members?.map(m=>[m.key,m.alias]));
  const changed=members.flatMap(({key,alias})=>previous.has(key) && previous.get(key)!==alias.trim() ? [{key,alias:alias.trim()}] : []);
  if (!changed.length) return;
  if (members.length===previous.size && members.every(m=>previous.has(m.key) && !m.alias.trim()))
    return {chatId,version,clearMembers:true};
  return {chatId,version,members:changed};
}

// Local examples only. Explicit form of address wins over relationship, and
// a follow-up continues the topic without repeating the greeting.
export function communicationSample(p:CommunicationProfile, scene:string) {
  const prefix=p.never || !p.alias.trim()?'':p.alias.trim()+'，';
  const polite=p.pron==='您' || (p.pron==='自然' && ['直属上级','其他上级','老板','客户','师长'].includes(p.role));
  const you=polite?'您':'你';
  const voice=p.style!=='跟随我的习惯'?p.style:polite?'正式礼貌':p.familiar==='非常熟悉'?'亲切熟络'
    :p.role==='直属下属'?'简洁直接':'自然随和';
  if (scene==='请假') {
    const ask=voice==='简洁直接'?'后天想请一天假，可以吗？'
      :voice==='亲切熟络'?'我后天想请一天假，'+you+'看行吗？':'我后天想请一天假，'+you+'看可以吗？';
    return [prefix+ask,'可以，记得提申请。','好的，谢谢。'];
  }
  if (scene==='协调时间') {
    const ask=voice==='简洁直接'?'明天下午有空过下方案吗？'
      :voice==='委婉沟通' || voice==='正式礼貌'?'想跟'+you+'过一下方案，明天下午方便吗？'
      :'明天下午'+you+'有空吗？想一起过下方案。';
    return [prefix+ask,'三点以后有空。','那三点半方便吗？'];
  }
  let first=polite?'上次会上说的登录问题，您那边有进展了吗？':'上次会上说的登录问题，后来解决了吗？';
  let next='那环境大概什么时候能好？';
  if (voice==='正式礼貌') {
    first='上次会上提到的登录问题，'+you+'这边有新进展吗？'; next='那测试环境预计什么时候能恢复？';
  } else if (voice==='亲切熟络') {
    first='上次说的登录问题，后来咋样啦？'; next='那环境啥时候能用呀？';
  } else if (voice==='简洁直接') {
    first='登录问题解决了吗？'; next='环境什么时候能恢复？';
  } else if (voice==='委婉沟通') {
    first='想跟'+you+'确认一下，上次会上说的登录问题有进展了吗？'; next='那大概什么时候能继续测试呢？';
  }
  return [prefix+first,'还没，在等测试环境。',next];
}
