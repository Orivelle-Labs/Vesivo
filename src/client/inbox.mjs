// Only a continuous automatic grant has two explicit nulls. A missing
// deadline, malformed record or ordinary grant must never become unlimited.
export const continuousInbox = g => g?.scope==='global' && g.automatic===true
 && g.expiresAtMs===null && g.maxWindowsPerChat===null;
export const readDeadline = g => continuousInbox(g) ? Infinity : Number.isSafeInteger(g?.expiresAtMs) ? g.expiresAtMs : 0;
export const hasReadWindow = (g,used) => continuousInbox(g) || used<g.maxWindowsPerChat;

// Runs in the owned worker, including while the WebView is hidden. Metadata
// ranks only schedule reads. Only a committed peer message creates an alert.
export class InboxMonitor {
 constructor(service) {
  this.service=service;
  this.reset(null);
 }
 reset(grantId) {
  this.grantId=grantId;
  this.recentIds={p2p:[],group:[]};
  this.nextPages={};
  this.priority=new Set();
  this.lastDiscoveryMs=this.lastReadMs=this.lastChat=this.error=null;
  this.turn=0;
 }
 view(grant) {
  if(!grant?.automatic||grant.grantId!==this.grantId)return undefined;
  const {recentIds,lastReadMs,lastDiscoveryMs,error}=this;
  return {recentIds,lastReadMs,lastDiscoveryMs,error,nextPages:this.nextPages};
 }
 current() {
  const s=this.service;
  if(s.closed||s.starting||s.stopping||s.maintenance||s.paused||s.sleeping||!s.verifiedConnection())return null;
  const g=s.globalRead();
  return g?.automatic&&!g.collectionPaused&&readDeadline(g)>s.now()?g:null;
 }
 cancel() { clearTimeout(this.timer);this.timer=null; }
 schedule(delay=1500) {
  if(this.running||this.timer||!this.current())return;
  this.timer=setTimeout(()=>{
   this.timer=null;
   this.service.track(this.run()).catch(()=>{});
  },delay);
  this.timer.unref?.();
 }
 async run() {
  if(this.running)return;
  this.cancel();
  const g=this.current();
  if(!g)return;
  if(this.grantId!==g.grantId)this.reset(g.grantId);
  const s=this.service,epoch=s.epoch;
  const current=()=>s.epoch===epoch&&this.current()?.grantId===g.grantId;
  this.running=true;
  let delay=3000;
  try{
   if(this.lastDiscoveryMs===null||s.now()-this.lastDiscoveryMs>=30000) {
    const pages={};
    for(const type of ['p2p','group']){
     if(!current())return;
     const {page}=await s.discover({chatType:type,recent:true});
     if(!current())return;
     pages[type]=page;
    }
    // Commit both pages together. The foreground uses these cursors only
    // to continue pagination on demand, never to start another poll.
    const next={};
    for(const [type,page] of Object.entries(pages)){
     this.rank(type,page.items);
     if(page.hasMore)next[type]=page.nextPageToken;
    }
    this.nextPages=next;
    this.lastDiscoveryMs=s.now();
    this.error=null;
    s.changed();
   }
   if(!current()||s.now()<g.approvedAtMs+1000)return;
   const chats=s.chats().filter(c=>c.selected&&c.readMode==='inherit'&&!c.paused&&c.decision==='allowed'&&c.actions.read_context);
   const usage=new Map(s.db.prepare('SELECT chat_id,windows_used,last_started_ms FROM usage WHERE grant_id=?').all(g.grantId).map(u=>[u.chat_id,u]));
   const due=new Set(chats.filter(c=>{
    const u=usage.get(c.chatId);
    return hasReadWindow(g,u?.windows_used??0)&&(u?.last_started_ms==null||s.now()-u.last_started_ms>=g.minIntervalMs);
   }).map(c=>c.chatId));
   if(!due.size){delay=5000;return;}
   // Reserve regular turns for old conversations, even under constant activity.
   const start=(chats.findIndex(c=>c.chatId===this.lastChat)+1)%chats.length;
   let chatId;
   if(this.turn++%3!==2)chatId=[...this.priority].find(id=>due.has(id));
   if(!chatId){
    for(let n=0;n<chats.length;n++){
     const id=chats[(start+n)%chats.length].chatId;
     if(due.has(id)){chatId=id;this.lastChat=id;break;}
    }
   }
   this.priority.delete(chatId);
   if(!current())return;
   await s.readWindow({chatId,grantId:g.grantId});
   if(!current())return;
   this.lastReadMs=s.now();
   this.error=null;
   s.changed();
  }catch(e){
   if(current()){
    this.error=e.kind==='rate_limit'?'飞书限流，稍后自动重试':e.kind==='permission'?'部分会话暂时无法读取':'收信暂时中断，稍后自动重试';
    delay=e.kind==='rate_limit'?60000:10000;
    s.changed();
   }
  }finally{
   this.running=false;
   this.schedule(delay);
  }
 }
 rank(type,items) {
  const previous=this.recentIds[type];
  const ids=items.filter(c=>c.selected&&c.readMode==='inherit'&&!c.paused&&c.decision==='allowed').map(c=>c.chatId);
  this.recentIds={...this.recentIds,[type]:ids};
  // A repeated message can leave the first chat at position zero. Recheck
  // it too, without equating an order change with an unread message.
  const moved=ids.filter((id,i)=>i===0||previous.length&&(previous.indexOf(id)<0||previous.indexOf(id)>i));
  const queued=previous.length?moved:ids.slice(0,3);
  this.priority=new Set([...queued,...this.priority].slice(0,60));
 }
}

// Only counts cross IPC. A change of account uses a different store, and a
// local midnight (including a DST transition) starts a new calendar window.
const cachedTraffic = new WeakMap();
export const invalidateTraffic = store => cachedTraffic.delete(store);
export function incomingTraffic(store, now, messageCount, bodyCount) {
 const today = new Date(now);
 today.setHours(0, 0, 0, 0);
 const key = [today.getTime(), new Date(now).getTimezoneOffset(), messageCount, bodyCount].join('/');
 const cached = cachedTraffic.get(store);
 if (cached?.key === key && now >= cached.at && now < cached.next) return cached.value;
 const bucket = () => ({p2p:0, group:0, mentions:0});
 const days = Array.from({length:7}, (_,i) => {
  const start = new Date(today);
  start.setDate(today.getDate() + i - 6);
  return {...bucket(), start:start.getTime()};
 });
 const hours = Array.from({length:24}, bucket);
 const active = new Set(), recent = new Set();
 const value = {days, hours, activeToday:0, activeWeek:0};
 let next = Infinity;
 const rows = store.db.prepare(`
  SELECT m.chat_id, c.chat_type, json_extract(m.message_json,'$.createTimeMs') AS at,
         CASE WHEN c.chat_type='group' THEN EXISTS (
           SELECT 1 FROM json_each(m.message_json,'$.mentionOpenIds') WHERE value=?
         ) ELSE 0 END AS mentioned
  FROM messages m JOIN chats c ON c.account_key=m.account_key AND c.chat_id=m.chat_id
  WHERE m.account_key=? AND m.baseline=0 AND m.first_seen_ms>=? AND c.chat_type IN ('p2p','group')
   AND json_extract(m.message_json,'$.msgType')!='system'
   AND NOT (json_extract(m.message_json,'$.sender.id')=? AND json_extract(m.message_json,'$.sender.type')='user')
   AND NOT coalesce(json_extract(m.message_json,'$.deleted'),0)
   AND NOT coalesce(json_extract(m.message_json,'$.bodyDeleted'),0)`);
 const owner = store.binding.userOpenId;
 for (const row of rows.iterate(owner,store.accountKey,days[0].start,owner)) {
  if (row.at < days[0].start) continue;
  if (row.at > now) { next = Math.min(next,row.at); continue; }
  const day = days.findLast(d => row.at >= d.start);
  day[row.chat_type]++;
  day.mentions += row.mentioned;
  active.add(row.chat_id);
  if (day === days[6]) {
   const hour = hours[new Date(row.at).getHours()];
   hour[row.chat_type]++;
   hour.mentions += row.mentioned;
   recent.add(row.chat_id);
  }
 }
 value.activeToday = recent.size;
 value.activeWeek = active.size;
 cachedTraffic.set(store, {key,at:now,next,value});
 return value;
}
