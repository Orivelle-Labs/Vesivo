// Local feasibility trial. No production configuration, SDK session, or disk credentials.
import { createHash, generateKeyPairSync, randomBytes, randomUUID, sign, timingSafeEqual } from 'node:crypto';

const LOGIN='/open-apis/authen/v1/authorize', TOKEN='/oauth/v3/token';
const IDENTITY='/open-apis/authen/v1/user_info', CHATS='/open-apis/im/v1/chats', HISTORY='/open-apis/im/v1/messages';
const MUTED='/open-apis/im/v1/chat_user_setting/batch_get_mute_status', READ='/open-apis/im/v1/messages/read_status';
const scopes=['im:chat:read','im:message:readonly','im:message.p2p_msg:get_as_user','im:message.group_msg:get_as_user'];
const hash=value=>createHash('sha256').update(value).digest('base64url');
const part=value=>Buffer.from(JSON.stringify(value)).toString('base64url');
const check=(ok,reason)=>{if(!ok)throw new Error(reason);};
const chatId=x=>typeof x==='string' && /^oc_[a-zA-Z0-9_-]+$/.test(x);
const messageId=x=>typeof x==='string' && /^om_[a-zA-Z0-9_-]+$/.test(x);
const app='cli_local_trial';

// Bind the entire experiment to one ephemeral loopback listener. Do not
// accept a remote OAuth server, private browser storage or a real tenant.
export function trial(origin,now=Date.now) {
  const local=new URL(origin);
  check(local.origin===origin && local.protocol==='http:' && local.hostname==='127.0.0.1' && local.port,'loopback required');
  const callback=origin+'/callback';
  const verifier=randomBytes(48).toString('base64url'), state=randomBytes(32).toString('base64url');
  const {privateKey,publicKey}=generateKeyPairSync('ec',{namedCurve:'prime256v1'});
  const jwk=publicKey.export({format:'jwk'});
  const expires=now()+120_000;
  let used=false, stopped=false, access, until=0, owner, tenant;
  const authorized=new Map(), checkpoints=new Map(), messages=new Map(), events=new Set();
  const ongoing=new Map();
  const controller=new AbortController();
  function stop() {
    stopped=true;access=owner=tenant=undefined;
    messages.clear();authorized.clear();checkpoints.clear();events.clear();
    controller.abort();
  }
  function checkSession(){
    if(access && now()>=until)stop();
    check(!stopped && access,'login required');
  }
  function authorize(){
    check(!used && !stopped && now()<expires,'expired login');
    const url=new URL(LOGIN,origin);
    url.search=new URLSearchParams({client_id:app,response_type:'code',redirect_uri:callback,
      state,code_challenge_method:'S256',code_challenge:hash(verifier),scope:scopes.join(' ')});
    return url.href;
  }
  function proof(method,url,token) {
    const header=part({typ:'dpop+jwt',alg:'ES256',jwk});
    const claims=part({jti:randomUUID(),htm:method,htu:url.origin+url.pathname,iat:Math.floor(now()/1000),
      ...(token?{ath:hash(token)}:{})});
    const input=header+'.'+claims;
    return input+'.'+sign('sha256',Buffer.from(input),{key:privateKey,dsaEncoding:'ieee-p1363'}).toString('base64url');
  }
  async function request(path,query,body) {
    const exchange=path===TOKEN;
    if(!exchange)checkSession();
    check(!stopped,'login required');
    const url=new URL(path,origin);
    check(url.origin===origin && [TOKEN,IDENTITY,CHATS,HISTORY,READ,MUTED].includes(path),'unsupported endpoint');
    if(query)url.search=new URLSearchParams(query);
    const method=body?'POST':'GET';
    check((method==='POST')===[TOKEN,READ,MUTED].includes(path),'read-only operation');
    const headers={DPoP:proof(method,url,exchange?undefined:access)};
    if(!exchange)headers.Authorization='DPoP '+access;
    if(body)headers['Content-Type']='application/json; charset=utf-8';
    const r=await fetch(url,{method,headers,body:body?JSON.stringify(body):undefined,redirect:'error',credentials:'omit',
      signal:AbortSignal.any([controller.signal,AbortSignal.timeout(4000)])});
    if([401,403].includes(r.status)) stop();
    check(r.ok && !stopped,'request denied');
    const v=await r.json();
    if(!exchange)checkSession();
    check(!stopped && !v.error && (exchange ? v.code==null || v.code===0 : v.code===0 && v.data),'invalid response');
    return exchange?v:v.data;
  }
  async function finish(href){
    const url=new URL(href), q=url.searchParams;
    check(!used && !stopped && now()<expires,'expired login');
    check(url.origin===origin && url.pathname==='/callback' && !url.username && !url.password && !url.hash,'wrong callback');
    const got=Buffer.from(q.get('state')??''), expected=Buffer.from(state);
    check(q.getAll('state').length===1 && got.length===expected.length && timingSafeEqual(got,expected),'wrong state');
    used=true;
    try {
      check(!q.has('error') && q.getAll('code').length===1 && q.get('code') && q.get('code').length<=512,'authorization cancelled');
      const t=await request(TOKEN,null,{grant_type:'authorization_code',client_id:app,client_secret:'synthetic-app-secret',
        redirect_uri:callback,code:q.get('code'),code_verifier:verifier});
      check(t.token_type?.toLowerCase()==='dpop' && typeof t.access_token==='string' && t.access_token
        && Number.isSafeInteger(t.expires_in) && t.expires_in>0,'protected token required');
      const granted=new Set(t.scope?.split(/\s+/));
      check(scopes.every(x=>granted.has(x)) && granted.size===scopes.length,'unexpected scope');
      access=t.access_token;until=now()+1000*Math.min(t.expires_in,1800);
      const identity=await request(IDENTITY);
      check(identity.open_id==='ou_me' && identity.tenant_key==='tenant_lab','wrong account');
      owner=identity.open_id;tenant=identity.tenant_key;
    } catch(error){stop();throw error;}
  }
  async function pages(path,query){
    const seen=new Set(), rows=[];
    let cursor;
    for(let i=0;i<8;i++){
      const data=await request(path,{...query,page_size:50,...(cursor?{page_token:cursor}:{})});
      check(Array.isArray(data.items) && data.items.length<=50 && typeof data.has_more==='boolean','invalid page');
      rows.push(...data.items);
      if(!data.has_more)return rows;
      cursor=data.page_token;
      check(typeof cursor==='string' && cursor.length && cursor.length<=2048 && !seen.has(cursor),'invalid cursor');
      seen.add(cursor);
    }
    throw new Error('incomplete window');
  }
  async function discover(selected,startSec){
    check(owner && !authorized.size && Number.isSafeInteger(startSec) && startSec>0
      && Array.isArray(selected) && selected.length>0 && selected.length<=100
      && new Set(selected).size===selected.length && selected.every(chatId),'invalid scope');
    const requested=[...selected];
    const chats=await pages(CHATS,{types:'p2p,group',sort_type:'ByActiveTimeDesc',user_id_type:'open_id'});
    const available=new Map();
    for(const c of chats){
      check(chatId(c.chat_id) && !available.has(c.chat_id),'invalid chat');
      available.set(c.chat_id,c);
    }
    const groups=[];
    for(const id of requested){
      const c=available.get(id);
      check(c && (c.chat_mode==='group' || c.chat_mode==='p2p' && c.p2p_target_type==='user'),'missing selected chat');
      if(c.chat_mode==='group')groups.push(id);
    }
    const mute=groups.length ? await request(MUTED,null,{chat_ids:groups}) : {items:[]};
    check(groups.every(id=>mute.items?.some(x=>x.chat_id===id && typeof x.is_muted==='boolean')),'missing mute setting');
    checkSession();
    check(!authorized.size,'scope changed');
    for(const id of requested)authorized.set(id,{startSec,mode:available.get(id).chat_mode});
    return {seen:available.size,selected:authorized.size,muted:mute.items.filter(x=>x.is_muted).length};
  }
  async function collect(id,endSec){
    checkSession();
    const chat=authorized.get(id);
    check(!stopped && chat && Number.isSafeInteger(endSec),'not selected');
    const last=checkpoints.get(id)??chat.startSec;
    if(endSec<=last)return 0;
    const start=Math.max(chat.startSec,last-2);
    const page=await pages(HISTORY,{container_id_type:'chat',container_id:id,start_time:start,end_time:endSec,sort_type:'ByCreateTimeAsc',card_msg_content_type:'user_card_content'});
    const staged=new Map();
    for(const row of page){
      const ms=Number(row.create_time);
      check(row.chat_id===id && messageId(row.message_id) && Number.isSafeInteger(ms)
        && ms>=start*1000 && ms<endSec*1000 && row.sender?.sender_type==='user' && row.sender.id_type==='open_id'
        && typeof row.sender.id==='string' && row.sender.id.startsWith('ou_'),'wrong history row');
      const key=id+'/'+row.message_id;
      // The experiment only measures coverage. No message body is logged,
      // persisted or passed to a model, including the event's message body.
      staged.set(key,{id:row.message_id,own:row.sender.id===owner,mode:chat.mode,
        mention:!!row.mentions?.some(x=>x.id_type==='open_id' && x.id===owner),parent:row.parent_id});
    }
    checkSession();
    check(authorized.get(id)===chat,'scope changed');
    const before=messages.size;
    for(const [k,v] of staged)messages.set(k,v);
    checkpoints.set(id,endSec);
    return messages.size-before;
  }
  function sync(id,endSec){
    const prev=ongoing.get(id)??Promise.resolve();
    const run=prev.then(()=>collect(id,endSec));
    ongoing.set(id,run);
    return run.finally(()=>{if(ongoing.get(id)===run)ongoing.delete(id);});
  }
  // This is the event dispatcher boundary, after Feishu SDK decoding.
  // Only a hint for an approved group. A push cannot introduce a new chat,
  // supply the message body to ingest, or affect a private-chat checkpoint.
  async function hint(event,endSec){
    const h=event?.header, m=event?.event?.message;
    if(!owner || h?.event_type!=='im.message.receive_v1' || h.app_id!==app || h.tenant_key!==tenant
      || typeof h.event_id!=='string' || !h.event_id || events.has(h.event_id)
      || m?.chat_type!=='group' || authorized.get(m.chat_id)?.mode!=='group')return 0;
    events.add(h.event_id);
    if(events.size>256)events.delete(events.keys().next().value);
    return sync(m.chat_id,endSec);
  }
  async function readStatus(ids){
    const known=new Set([...messages.values()].map(m=>m.id));
    check(ids.length>0 && ids.length<=50 && new Set(ids).size===ids.length && ids.every(id=>known.has(id)),'unknown message');
    const data=await request(READ,null,{message_ids:ids});
    return ids.map(id=>{
      const rows=data.items?.filter(x=>x.message_id===id);
      return !data.invalid_message_ids?.includes(id) && rows?.length===1 && typeof rows[0].is_read==='boolean'
        ?rows[0].is_read:null;
    });
  }
  function report(){
    const rows=[...messages.values()];
    return {unique:rows.length,direct:rows.filter(v=>v.mode==='p2p').length,group:rows.filter(v=>v.mode==='group').length,
      mentions:rows.filter(v=>v.mention).length,ownReplies:rows.filter(v=>v.own && v.parent).length};
  }
  return {authorize,finish,discover,sync,hint,readStatus,report,stop};
}
