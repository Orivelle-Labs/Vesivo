import { nextTick, type Ref } from 'vue';

// Date headings share the same transition group as the rows. Measure before
// any row leaves the flow so consecutive removals keep distinct positions.
export function useTaskExit(feed:Ref<HTMLElement|undefined>) {
  const tops=new Map<HTMLElement,number>();
  function prepareExit() {
    const list=feed.value;
    if (!list || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const top=list.scrollTop, bottom=top+list.clientHeight;
    for (const row of list.querySelectorAll<HTMLElement>(':scope > :is(.task,.group)')) {
      const y=row.offsetTop;
      if (y>=bottom) break;
      if (y+row.offsetHeight>top) tops.set(row,y);
    }
    void nextTick(()=>{
      const visible=[...tops];
      tops.clear();
      if (feed.value!==list || !list.isConnected) return;
      // Only the visible survivors need to move. Read their new positions
      // together, then flush the starting transforms once for the whole list.
      const moves=visible.map(([el,y])=>({el,dy:y-top-el.offsetTop+list.scrollTop})).filter(m=>m.dy);
      for (const {el,dy} of moves) el.style.transform='translateY('+dy+'px)';
      if (moves.length) void list.offsetHeight;
      for (const {el} of moves) {
        el.classList.add('vt-task-move');
        el.style.transform='';
      }
      for (const {el} of moves) void Promise.allSettled(el.getAnimations().map(a=>a.finished))
        .then(()=>el.classList.remove('vt-task-move'));
      // The keyed pane is replaced on the next selection. Removing this
      // class earlier would restart its ordinary mount animation.
      list.closest('.board')?.querySelector(':scope > :is(.right,.blank)')?.classList.add('vt-task-in');
      list.querySelector(':scope > .blank')?.classList.add('vt-task-in');
    });
  }
  // Vue's CSS leave hook forces a reflow for every removed entry, even
  // offscreen ones. Bypass it and keep only visible rows until they fade.
  function leaveRow(el:Element, done:()=>void) {
    if (!(el instanceof HTMLElement)) return done();
    const top=tops.get(el);
    if (top===undefined) return done();
    tops.delete(el);
    el.inert=true;
    el.style.setProperty('--row-top',top+'px');
    el.classList.add('vt-task-leave-active');
    void nextTick(()=>Promise.allSettled(el.getAnimations().map(a=>a.finished)).then(()=>done()));
  }
  return {prepareExit,leaveRow};
}
