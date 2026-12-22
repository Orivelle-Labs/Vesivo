// All peers run on a single ephemeral IPv4 loopback socket. This server is
// a synthetic provider, not a Feishu endpoint or a real SDK connection.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createHash, createPublicKey, randomUUID, verify } from 'node:crypto';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { trial } from '../../../tools/feishu-web/read-only.mjs';

const cases=JSON.parse(readFileSync(new URL('../../fixtures/feishu-web.json',import.meta.url)));
const start=1700000000, end=start+10;
const sha=value=>createHash('sha256').update(value).digest('base64url');
const event=(id,chat='oc_group')=>({schema:'2.0',header:{app_id:'cli_local_trial',tenant_key:'tenant_lab',
  event_id:id,event_type:'im.message.receive_v1'},event:{message:{chat_id:chat,chat_type:'group',content:'untrusted event text'}}});
const frame=data=>{
  const bytes=Buffer.from(JSON.stringify(data));
  const prefix=Buffer.alloc(4);
  assert.ok(bytes.length>=126 && bytes.length<65536);
  prefix[0]=0x81;prefix[1]=126;prefix.writeUInt16BE(bytes.length,2);
  return Buffer.concat([prefix,bytes]);
};

async function fixture(t){
  const code=randomUUID(), token=randomUUID(), proofs=new Set(), observed=[], covered=new Set(), sockets=new Set();
  const opts={};
  const failures=[];
  let origin,challenge,scope,redeemed=false,linked=false,jwk,url,callback;
  const peer=createServer((req,res)=>{
    const send=(status,body)=>{res.writeHead(status,{'Content-Type':'application/json','Cache-Control':'no-store'});res.end(JSON.stringify(body));};
    const handle=async()=>{
      const dest=new URL(req.url,origin);
      assert.equal(req.headers.host,new URL(origin).host);
      assert.equal(dest.origin,origin);
      assert.equal(req.headers.cookie,undefined);
      const path=dest.pathname,q=dest.searchParams;
      if(path==='/open-apis/authen/v1/authorize'){
        assert.equal(req.method,'GET');
        assert.equal(q.get('response_type'),'code');
        assert.equal(q.get('client_id'),'cli_local_trial');
        assert.equal(q.get('redirect_uri'),origin+'/callback');
        assert.equal(q.get('code_challenge_method'),'S256');
        assert.equal(q.has('code_verifier') || q.has('client_secret'),false);
        challenge=q.get('code_challenge'); scope=q.get('scope');
        assert.ok(challenge && scope.includes('im:message:readonly') && !scope.includes('send_as_user'));
        callback=new URL('/callback',origin);
        callback.search=new URLSearchParams({state:q.get('state'),code});
        res.writeHead(302,{Location:callback.href,'Cache-Control':'no-store'});res.end();return;
      }
      if(path==='/callback'){
        assert.equal(req.method,'GET');
        try {
          await client.finish(dest.href);
          linked=true;
          res.writeHead(303,{Location:'/linked','Referrer-Policy':'no-referrer','Cache-Control':'no-store'});res.end();
        }
        catch {send(400,{ok:false});}
        return;
      }
      if(path==='/linked'){
        assert.equal(req.method,'GET');assert.equal(req.headers.referer,undefined);
        assert.equal(dest.search,'');assert.equal(linked,true);
        send(200,{ok:true});return;
      }
      const [header,claims,sig]=req.headers.dpop.split('.');
      const h=JSON.parse(Buffer.from(header,'base64url')),p=JSON.parse(Buffer.from(claims,'base64url'));
      assert.equal(h.typ,'dpop+jwt');assert.equal(h.alg,'ES256');assert.equal(h.jwk.crv,'P-256');
      assert.equal(h.jwk.d,undefined);
      jwk??=h.jwk;
      assert.deepEqual(h.jwk,jwk);
      assert.ok(verify('sha256',Buffer.from(header+'.'+claims),
        {key:createPublicKey({key:jwk,format:'jwk'}),dsaEncoding:'ieee-p1363'},Buffer.from(sig,'base64url')));
      assert.equal(p.htm,req.method);assert.equal(p.htu,origin+path);
      assert.equal(p.iat,Math.floor(now/1000));
      assert.ok(p.jti && !proofs.has(p.jti)); proofs.add(p.jti);
      let body;
      if(req.method==='POST'){
        const chunks=[];for await(const chunk of req)chunks.push(chunk);
        body=JSON.parse(Buffer.concat(chunks));
      }
      if(path==='/oauth/v3/token'){
        assert.equal(req.headers.authorization,undefined);assert.equal(p.ath,undefined);
        assert.equal(req.method,'POST');assert.equal(redeemed,false);
        assert.equal(body.grant_type,'authorization_code');
        assert.equal(body.code,code);
        assert.equal(body.client_id,'cli_local_trial');
        assert.equal(body.client_secret,'synthetic-app-secret');
        assert.equal(body.redirect_uri,origin+'/callback');
        assert.equal(sha(body.code_verifier),challenge);
        redeemed=true;
        send(200,{access_token:token,expires_in:7200,scope,token_type:'DPoP',...opts.token});return;
      }
      assert.equal(req.headers.authorization,'DPoP '+token);assert.equal(p.ath,sha(token));
      const query=Object.fromEntries(q);
      const item=cases.find(c=>c.path===path && c.method===req.method
        && JSON.stringify(c.body)===JSON.stringify(body)
        && new URLSearchParams(c.query).toString()===q.toString());
      assert.ok(item,'unexpected path or parameters: '+path);
      covered.add(item);observed.push(item.operation);
      if(opts.reject && item.operation===opts.reject){send(403,{code:99991663});return;}
      const data=structuredClone(item.data);
      if(opts.wrongAccount && item.operation==='userInfo')data.tenant_key='another-tenant';
      if(opts.hidePrivate && item.operation==='listChats')data.items=data.items.filter(c=>c.chat_mode!=='p2p');
      if(opts.cursorLoop && query.page_token==='next'){data.has_more=true;data.page_token='next';}
      if(opts.foreignRow && item.operation==='listMessages')data.items[0].chat_id='oc_unselected';
      if(opts.inject && item.operation==='listMessages')await opts.inject();
      send(200,{code:0,data});
    };
    handle().catch(e=>{failures.push(e);send(500,{code:1});});
  });
  // The wire payload here models the SDK's already-decoded event. A real
  // Feishu connection also needs the official SDK's authentication and framing.
  peer.on('upgrade',(req,socket)=>{
    if(req.url!=='/events' || req.headers.host!==new URL(origin).host || !redeemed)return socket.destroy();
    const accept=createHash('sha1').update(req.headers['sec-websocket-key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: '+accept+'\r\n\r\n');
    sockets.add(socket);socket.on('close',()=>sockets.delete(socket));socket.on('error',()=>socket.destroy());
    for(const v of [event('out','oc_unselected'),event('private','oc_dm'),
      {...event('bad'),header:{...event('bad').header,tenant_key:'other'}},event('valid'),event('valid')]) socket.write(frame(v));
    socket.end(Buffer.from([0x88,2,0x03,0xe8]));
  });
  peer.listen(0,'127.0.0.1');await once(peer,'listening');
  origin='http://127.0.0.1:'+peer.address().port;
  let now=Date.now();
  const client=trial(origin,()=>now);
  t.after(async()=>{
    client.stop();
    for(const socket of sockets)socket.destroy();
    peer.closeAllConnections();
    await new Promise(resolve=>peer.close(resolve));
    if(failures.length)throw failures[0];
  });
  async function begin(){
    url=client.authorize();
    const response=await fetch(url,{redirect:'manual'});
    assert.equal(response.status,302);assert.equal(response.headers.get('location'),callback.href);
    return callback;
  }
  async function login(){
    const response=await fetch(await begin(),{redirect:'manual'});
    assert.equal(response.status,303);assert.equal(response.headers.get('location'),'/linked');
    assert.deepEqual(await (await fetch(origin+'/linked',{redirect:'error'})).json(),{ok:true});
  }
  return {client,origin,opts,observed,covered,begin,login,advance:ms=>{now+=ms;}};
}

async function browserLogin(client,origin){
  const {chromium}=await import('@playwright/test');
  const browser=await chromium.launch({headless:true,
    executablePath:process.env.VESIVO_UI_CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    args:['--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-breakpad']});
  try{
    const page=await browser.newPage({serviceWorkers:'block'});
    const navigations=[];
    page.on('request',req=>{
      if(req.isNavigationRequest())navigations.push(new URL(req.url()).pathname);
    });
    await page.route('**/*',route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
    const response=await page.goto(client.authorize(),{timeout:5000});
    assert.equal(response.status(),200);
    assert.equal(page.url(),origin+'/linked');
    assert.deepEqual(await response.json(),{ok:true});
    assert.deepEqual(navigations,['/open-apis/authen/v1/authorize','/callback','/linked']);
  }finally{await browser.close();}
}

test('local Web login + SDK event hints + user history preserve unread and offline coverage', {timeout:20000},async t=>{
  const {client,origin,observed,covered,login}=await fixture(t);
  const browser=process.env.VESIVO_WEB_BROWSER==='1';
  if(browser)await browserLogin(client,origin);
  else await login();
  assert.deepEqual(await client.discover(['oc_group','oc_dm'],start),{seen:3,selected:2,muted:0});
  const ws=new WebSocket(origin.replace('http:','ws:')+'/events');
  const hints=[];
  ws.addEventListener('message',e=>hints.push(client.hint(JSON.parse(e.data),end)));
  await once(ws,'close');
  assert.deepEqual(await Promise.all(hints),[0,0,0,1,0]);
  assert.equal(observed.filter(x=>x==='listMessages').length,1);
  assert.equal(client.report().direct,0);
  assert.equal(await client.sync('oc_dm',end),2);
  assert.equal(await client.sync('oc_group',end+10),1);
  assert.equal(await client.sync('oc_dm',end+10),1);
  assert.equal(await client.sync('oc_dm',end+10),0);
  assert.deepEqual(await client.readStatus(['om_mention','om_new','om_offline']),[true,false,null]);
  assert.deepEqual(client.report(),{unique:5,direct:3,group:2,mentions:1,ownReplies:1});
  assert.equal(covered.size,cases.length);
  assert.equal(observed.length,cases.length);
  await assert.rejects(client.sync('oc_unselected',end),/not selected/);
  await assert.rejects(client.readStatus(['om_private']),/unknown message/);
  assert.equal(observed.length,cases.length);
  t.diagnostic(JSON.stringify({transport:'loopback',browser,sdkEventFrames:hints.length,matchedRequests:covered.size,...client.report()}));
});

test('callback state, duplicate parameters, origin and one-use code are enforced',async t=>{
  assert.throws(()=>trial('https://accounts.feishu.cn'),/loopback/);
  const {client,begin,observed}=await fixture(t);
  const callback=await begin(),bad=new URL(callback);
  bad.searchParams.set('state','wrong');
  await assert.rejects(client.finish(bad),/wrong state/);
  await assert.rejects(client.finish(callback.href+'&state=duplicate'),/wrong state/);
  await assert.rejects(client.finish(callback.href.replace('/callback','/not-callback')),/wrong callback/);
  assert.equal(observed.length,0);
  await client.finish(callback);
  await assert.rejects(client.finish(callback),/expired login/);
  assert.deepEqual(observed,['userInfo']);
});

for(const [reason,options] of [
  ['unbound token',{token:{token_type:'Bearer'}}],['insufficient grant',{token:{scope:'im:chat:read'}}],
  ['different tenant',{wrongAccount:true}],['late callback',{late:true}],
])test('local OAuth stops on '+reason,async t=>{
  const {client,begin,observed,opts,advance}=await fixture(t);
  Object.assign(opts,options);
  const callback=await begin();
  if(options.late)advance(120001);
  await assert.rejects(client.finish(callback));
  await assert.rejects(client.discover(['oc_dm'],start));
  assert.ok(observed.every(v=>v==='userInfo'));
});

test('a group-only directory cannot pass private-chat parity',async t=>{
  const {client,login,opts,observed}=await fixture(t);
  opts.hidePrivate=true;await login();
  await assert.rejects(client.discover(['oc_dm','oc_group'],start),/missing selected chat/);
  assert.equal(observed.includes('listMessages'),false);
});

test('invalid pages never advance checkpoints, revocation drops the session',async t=>{
  const {client,login,opts,observed}=await fixture(t);
  await login();await client.discover(['oc_group','oc_dm'],start);
  opts.cursorLoop=true;
  await assert.rejects(client.sync('oc_dm',end),/invalid cursor/);
  assert.equal(client.report().unique,0);
  opts.cursorLoop=false;opts.foreignRow=true;
  await assert.rejects(client.sync('oc_dm',end),/wrong history row/);
  assert.equal(client.report().unique,0);
  opts.foreignRow=false;
  assert.equal(await client.sync('oc_dm',end),2);
  opts.reject='listMessages';
  await assert.rejects(client.sync('oc_group',end),/request denied/);
  const before=observed.length;
  await assert.rejects(client.sync('oc_dm',end+10));
  assert.equal(client.report().unique,0);
  assert.equal(observed.length,before);
});

test('stopping during a user read discards the response and the queued catch-up',async t=>{
  const {client,login,opts,observed}=await fixture(t);
  await login();await client.discover(['oc_group'],start);
  opts.inject=()=>client.stop();
  const results=await Promise.allSettled([client.hint(event('valid'),end),client.sync('oc_group',end+10)]);
  assert.ok(results.every(r=>r.status==='rejected'));
  assert.equal(observed.filter(op=>op==='listMessages').length,1);
  assert.equal(client.report().unique,0);
  assert.equal(await client.hint(event('after'),end+10),0);
});

test('concurrent hints share a checkpoint and expiry stops further reads',async t=>{
  const {client,login,observed,advance}=await fixture(t);
  await login();await client.discover(['oc_group'],start);
  assert.deepEqual(await Promise.all([client.hint(event('one'),end),client.hint(event('two'),end)]),[1,0]);
  assert.equal(observed.filter(op=>op==='listMessages').length,1);
  advance(1800000);
  await assert.rejects(client.sync('oc_group',end+10),/login required/);
  assert.equal(client.report().unique,0);
  assert.equal(observed.filter(op=>op==='listMessages').length,1);
});
