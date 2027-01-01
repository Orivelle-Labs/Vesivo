import { onUpdated, watch, type Ref } from 'vue';

type Axis = 'x' | 'y' | undefined;

// Decide once from cumulative movement. Give near-diagonal starts a little
// more travel before choosing, and leave vertical scrolling to the browser.
export function swipeAxis(x:number, y:number):Axis {
  const a=Math.abs(x), b=Math.abs(y);
  if (Math.max(a,b)<8) return;
  if (a>=1.2*b) return 'x';
  if (b>=1.2*a) return 'y';
  if (Math.max(a,b)>=16) return a>b?'x':'y';
}

type Row = {
  el:HTMLElement; key:string; handle:HTMLButtonElement; action:HTMLButtonElement;
  width:number; reveal:number;
};
type Gesture = {row:Row; axis?:Axis; x:number; y:number; pull:number};

/**
 * One delegated gesture per list. Keep the key, handle and target captured at
 * the start, even when the pointer crosses a row or the list is republished.
 * Only an opted-in pointer drag can commit. A trackpad only reveals the button.
 */
export function useRowSwipe(feed:Readonly<Ref<HTMLElement|undefined>>, commit?:(key:string)=>void) {
  let active:Row|undefined, top=0, suppressClick=false;
  let pointer:(Gesture & {id:number; initial:number; canCommit:boolean})|undefined, wheel:Gesture|undefined;
  let timer:ReturnType<typeof setTimeout>|undefined;

  function find(target:EventTarget|null) {
    const el=target instanceof Element ? target.closest<HTMLElement>('[data-swipe-key]') : null;
    const key=el?.dataset.swipeKey;
    if (!el || !key || !feed.value?.contains(el) || el.closest('[inert]')) return;
    const handle=el.querySelector<HTMLButtonElement>('[data-swipe-handle]');
    const action=el.querySelector<HTMLButtonElement>('[data-swipe-action]');
    if (!handle || !action || handle.disabled || action.disabled) return;
    const width=el.clientWidth;
    if (width) return {el,key,handle,action,width,reveal:width<=270?65:75};
  }
  function valid(r:Row) {
    return feed.value?.contains(r.el) && r.el.dataset.swipeKey===r.key && r.el.contains(r.handle)
      && r.el.contains(r.action) && !r.handle.disabled && !r.action.disabled && !r.el.closest('[inert]');
  }
  function fold() {
    if (!active) return;
    const {el,action}=active;
    active=undefined;
    delete el.dataset.swipeState;
    el.style.removeProperty('--swipe-pull');
    el.style.removeProperty('--swipe-height');
    action.inert=false;
  }
  function reset() {
    clearTimeout(timer);
    pointer=wheel=undefined;
    fold();
  }
  function paint(r:Row, amount:number, state:'moving'|'open'|'armed') {
    if (active && active.el!==r.el) fold();
    if (!active) r.el.style.setProperty('--swipe-height',r.el.offsetHeight+'px');
    active=r;
    r.el.dataset.swipeState=state;
    r.el.style.setProperty('--swipe-pull',amount+'px');
    r.action.inert=state!=='open';
    if (state==='open') top=feed.value?.scrollTop ?? 0;
  }
  function settle(g:Gesture) {
    if (g.axis!=='x') return;
    if (valid(g.row) && g.pull>=g.row.reveal*.43) paint(g.row,g.row.reveal,'open');
    else fold();
  }
  function settleWheel() {
    clearTimeout(timer);
    if (wheel) {
      // Return an isolated, sub-threshold vertical nudge unless it's the
      // remainder of a swipe that already opened an action.
      if (!wheel.axis && !active && feed.value && Math.abs(wheel.y)>Math.abs(wheel.x))
        feed.value.scrollTop+=wheel.y;
      settle(wheel);
    }
    wheel=undefined;
  }
  function down(e:PointerEvent) {
    if (!e.isPrimary) return reset();
    // Ignore the click synthesized by a drag, never a new press on its action.
    suppressClick=false;
    settleWheel();
    if (active && !active.el.contains(e.target as Node)) fold();
    if (e.button!==0 || !(e.target instanceof Element)) return;
    const row=find(e.target);
    if (!row) return;
    // The exposed button can be dragged back too. Capture on the pressed
    // button so a tap still activates it, but never commit from that drag.
    const fromAction=row.action.contains(e.target);
    if (fromAction ? active?.el!==row.el : !row.handle.contains(e.target)) return;
    const initial=active?.el===row.el ? row.reveal : 0;
    pointer={row,id:e.pointerId,x:e.clientX,y:e.clientY,initial,pull:initial,canCommit:!!commit && !fromAction};
    (fromAction ? row.action : row.handle).setPointerCapture(e.pointerId);
  }
  function move(e:PointerEvent) {
    const g=pointer;
    if (!g || e.pointerId!==g.id || g.axis==='y') return;
    const dx=g.x-e.clientX;
    g.axis??=swipeAxis(dx,e.clientY-g.y);
    if (!g.axis) return;
    suppressClick=true;
    if (g.axis==='y') return;
    e.preventDefault();
    const {row}=g;
    g.pull=Math.max(0,g.initial+dx);
    const excess=Math.max(0,g.pull-row.reveal);
    const width=g.canCommit ? Math.min(row.width*.58,g.pull-excess*.25) : Math.min(row.reveal,g.pull);
    paint(row,width,g.canCommit && g.pull>=row.width/2?'armed':'moving');
  }
  function up(e:PointerEvent) {
    const g=pointer;
    if (!g || e.pointerId!==g.id) return;
    pointer=undefined;
    if (e.type!=='pointerup' || g.axis==='y' || !valid(g.row)) return fold();
    if (g.axis==='x' && g.canCommit && commit && g.pull>=g.row.width/2) {
      fold();
      commit(g.row.key);
    } else settle(g);
  }

  function roll(e:WheelEvent) {
    if (pointer || e.ctrlKey || e.metaKey) return;
    const scale=e.deltaMode===1?16:e.deltaMode===2?feed.value?.clientHeight || 1:1;
    const shifted=e.shiftKey && !e.deltaX;
    const x=(shifted?e.deltaY:e.deltaX)*scale, y=shifted?0:e.deltaY*scale;
    if (!x && !y) return;
    if (!wheel) {
      const row=find(e.target);
      if (!row) return;
      wheel={row,x:0,y:0,pull:active?.el===row.el?row.reveal:0};
    }
    clearTimeout(timer);
    timer=setTimeout(settleWheel,150);
    const g=wheel;
    if (g.axis==='y') return;
    if (!g.axis) {
      g.x+=x;
      g.y+=y;
      g.axis=swipeAxis(g.x,g.y);
      if (!g.axis) return e.preventDefault();
      if (g.axis==='y') {
        fold();
        // Return just the deltas withheld while deciding. This event and all
        // remaining vertical deltas use the native scroll and inertia.
        if (feed.value && g.y!==y) feed.value.scrollTop+=g.y-y;
        return;
      }
      g.pull+=g.x;
    } else g.pull+=x;
    e.preventDefault();
    g.pull=Math.max(0,Math.min(g.row.reveal,g.pull));
    paint(g.row,g.pull,'moving');
  }
  function click(e:MouseEvent) {
    if (suppressClick && e.detail) {
      suppressClick=false;
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (active?.handle.contains(e.target as Node)) {
      e.preventDefault();
      e.stopPropagation();
    }
    if (active?.action.contains(e.target as Node)) active.handle.focus({preventScroll:true});
    reset();
  }
  function keydown(e:KeyboardEvent) {
    if (e.isComposing || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.key==='ArrowLeft') {
      const row=find(e.target);
      if (!row || e.target!==row.handle) return;
      e.preventDefault();
      reset();
      paint(row,row.reveal,'open');
      row.action.focus({preventScroll:true});
    } else if (active && (e.key==='Escape' || e.key==='ArrowRight')) {
      e.preventDefault();
      const {handle,action}=active;
      if (e.target===action) handle.focus({preventScroll:true});
      reset();
    } else if (e.key==='ArrowUp' || e.key==='ArrowDown') reset();
  }
  onUpdated(()=>{
    const r=pointer?.row ?? wheel?.row ?? active;
    if (r && !valid(r)) reset();
  });
  watch(feed,(list,_,cleanup)=>{
    if (!list) return;
    const events=new AbortController(), signal=events.signal;
    document.addEventListener('pointerdown',down,{signal,capture:true});
    document.addEventListener('keydown',keydown,{signal});
    document.addEventListener('focusin',e=>{if (active && !active.el.contains(e.target as Node)) reset();},{signal});
    list.addEventListener('pointermove',move,{signal});
    list.addEventListener('pointerup',up,{signal});
    list.addEventListener('pointercancel',up,{signal});
    list.addEventListener('lostpointercapture',up,{signal});
    list.addEventListener('click',click,{signal,capture:true});
    list.addEventListener('wheel',roll,{signal,passive:false});
    list.addEventListener('scroll',()=>{
      if (active && !pointer && wheel?.axis!=='x' && Math.abs(list.scrollTop-top)>7) reset();
    },{signal,passive:true});
    window.addEventListener('blur',reset,{signal});
    cleanup(()=>{ events.abort(); reset(); });
  },{flush:'post'});
  return {reset};
}
