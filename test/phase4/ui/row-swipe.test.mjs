import test from 'node:test';
import assert from 'node:assert/strict';
import { createRenderer, nextTick, shallowRef } from 'vue';
import { useRowSwipe, swipeAxis } from '../../../client/composables/useRowSwipe.ts';

test('small starts wait for direction and near-diagonal ties prefer vertical scroll',()=>{
  assert.equal(swipeAxis(7,0),undefined);
  assert.equal(swipeAxis(-8,6),'x');
  assert.equal(swipeAxis(7,-9),'y');
  assert.equal(swipeAxis(12,11),undefined);
  assert.equal(swipeAxis(16,-15),'x');
  assert.equal(swipeAxis(16,16),'y');
});

// Give the composable real Vue lifecycle and event cancellation while keeping
// the row fixture independent of browser layout and inertia.
class Surface extends EventTarget {
  constructor(parent,selector) { super();this.parent=parent;this.selector=selector; }
  closest(selector) { return selector===this.selector ? this : this.parent?.closest(selector); }
  contains(child) { return child===this || !!child?.parent && this.contains(child.parent); }
  focus() { document.activeElement=this; }
  setPointerCapture(id) { this.captured=id; }
  send(type,target,init={}) {
    const event=Object.assign(new Event(type,{cancelable:true}),init);
    Object.defineProperty(event,'target',{value:target});
    this.dispatchEvent(event);
    return event.defaultPrevented;
  }
}
async function mount(t,commit=true) {
  t.mock.timers.enable({apis:['setTimeout']});
  const before=new Map(['Element','window','document'].map(key=>[key,globalThis[key]]));
  globalThis.Element=Surface;
  globalThis.window=new Surface();
  globalThis.document=new Surface();
  const list=new Surface(), feed=shallowRef(), closed=[];
  list.scrollTop=100;
  function row(swipeKey) {
    const el=new Surface(list,'[data-swipe-key]'), handle=new Surface(el,'[data-swipe-handle]'), action=new Surface(el,'[data-swipe-action]');
    const style=new Map();
    Object.assign(el,{dataset:{swipeKey},clientWidth:300,offsetHeight:76,
      querySelector:selector=>[handle,action].find(x=>x.selector===selector),
      style:{setProperty:style.set.bind(style),removeProperty:style.delete.bind(style)}});
    return {el,handle,action,style,state:()=>el.dataset.swipeState};
  }
  const a=row('a'), b=row('b');
  const renderer=createRenderer({createComment:()=>({}),insert(){},remove(){},parentNode(){},nextSibling(){}});
  const app=renderer.createApp({setup(){
    useRowSwipe(feed,commit?key=>closed.push(key):undefined);
    return ()=>null;
  }});
  app.mount({});
  t.after(()=>{
    app.unmount();
    for(const [key,value] of before) if (value===undefined) delete globalThis[key]; else globalThis[key]=value;
  });
  feed.value=list;
  await nextTick();
  return {a,b,feed,list,closed,
    wheel:(row,deltaX,deltaY)=>list.send('wheel',row.handle,{deltaX,deltaY}),
    pointer:(type,target,x=0,y=0)=>(type==='down'?document:list).send('pointer'+type,target,{
      button:0,isPrimary:true,pointerId:3,clientX:270-x,clientY:45+y}),
    click:target=>list.send('click',target,{detail:1}),
    key:(target,key)=>document.send('keydown',target,{key}),
    idle:()=>t.mock.timers.tick(150)};
}

test('trackpad stays on the initial row across diagonal movement and momentum, never commits',async t=>{
  const {a,b,list,wheel,idle,closed}=await mount(t);
  for (const args of [[a,2,2],[a,6,5],[b,2,2],[b,11,4],[b,35,16],[b,0,20],[b,800,90]]) assert.ok(wheel(...args));
  idle();
  assert.equal(a.state(),'open');
  assert.equal(b.state(),undefined);
  assert.equal(a.style.get('--swipe-pull'),'75px');
  assert.equal(a.style.get('--swipe-height'),'76px');
  wheel(b,0,3);wheel(b,1,2);idle();
  assert.equal(a.state(),'open');
  assert.equal(list.scrollTop,100);
  assert.ok(wheel(a,1,4));
  assert.equal(wheel(a,1,8),false);
  assert.equal(wheel(b,90,2),false,'the remainder of a vertical scroll stays native');
  assert.equal(list.scrollTop,104,'only the initially withheld scroll is replayed');
  assert.equal(a.state(),undefined);
  assert.equal(a.style.size,0);
  assert.deepEqual(closed,[]);
});

test('a short drag suppresses only its own click and immediately accepts the action',async t=>{
  const {a,b,pointer,click,closed}=await mount(t);
  pointer('down',a.handle);
  assert.equal(pointer('move',a.handle,12,7),true);
  pointer('move',b.handle,50,94);
  pointer('up',b.handle,50,94);
  assert.equal(click(a.handle),true);
  assert.equal(a.state(),'open');
  assert.equal(b.state(),undefined);
  pointer('down',a.action);
  pointer('up',a.action);
  assert.equal(click(a.action),false);
  assert.equal(document.activeElement,a.handle);
  assert.equal(a.state(),undefined);
  assert.deepEqual(closed,[]);
});

test('dragging on the exposed action folds or reveals, never clicks or commits',async t=>{
  const {a,pointer,click,key,closed}=await mount(t);
  key(a.handle,'ArrowLeft');
  for (const distance of [210,-56]) {
    pointer('down',a.action);
    pointer('move',a.action,distance,5);
    assert.equal(a.state(),'moving');
    pointer('up',a.action,distance,5);
    assert.equal(click(a.action),true);
    assert.equal(a.state(),distance>0?'open':undefined);
  }
  assert.deepEqual(closed,[]);
});

test('only a released, still valid drag past half width can close a conversation',async t=>{
  const {a,b,pointer,closed}=await mount(t);
  for (const kind of ['cancel','reverse','vertical','release','replaced']) {
    pointer('down',a.handle);
    if (kind==='vertical') pointer('move',a.handle,3,18);
    pointer('move',b.handle,159,94);
    if (kind!=='vertical') assert.equal(a.state(),'armed');
    if (kind==='reverse') pointer('move',a.handle,20,12);
    if (kind==='replaced') a.el.dataset.swipeKey='another';
    pointer(kind==='cancel'?'cancel':'up',b.handle);
    assert.equal(a.state(),undefined);
  }
  assert.deepEqual(closed,['a']);
});

test('a task drag can only reveal, and keyboard, scroll and unmount all dismiss',async t=>{
  const {a,b,pointer,list,feed,key,wheel,idle}=await mount(t,false);
  pointer('down',a.handle);
  pointer('move',b.handle,290,36);
  assert.equal(a.state(),'moving');
  pointer('up',b.handle);
  assert.equal(a.state(),'open');
  key(a.handle,'Escape');
  assert.equal(a.state(),undefined);
  assert.ok(key(b.handle,'ArrowLeft'));
  assert.equal(document.activeElement,b.action);
  assert.ok(key(b.action,'ArrowRight'));
  assert.equal(document.activeElement,b.handle);
  key(b.handle,'ArrowLeft');
  list.scrollTop+=19;
  list.send('scroll',list);
  assert.equal(b.state(),undefined);
  wheel(b,75,4);
  feed.value=undefined;
  await nextTick();
  idle();
  assert.equal(b.state(),undefined);
  assert.equal(wheel(a,75,4),false);
});
