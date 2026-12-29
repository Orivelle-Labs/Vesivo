import { onBeforeUnmount, ref, watch, type Ref } from 'vue';
import { paintBrandMark, wingPath, type BrandMotion } from '../brand-mark';
import { observeCompletions } from '../completion-feedback';
import { useClientStore } from '../stores/client';

function animateMark(host: HTMLElement, client: ReturnType<typeof useClientStore>) {
  const path = host.querySelector('path')!;
  const pointer = new AbortController();
  const { signal } = pointer;
  let idle = 0, hover = 0, frame = 0;
  function rest() {
    cancelAnimationFrame(frame);
    delete host.dataset.motion;
    path.removeAttribute('transform');
  }
  function play(motion: BrandMotion) {
    // A completion takes priority over a hover, and both over a wing beat.
    const current = host.dataset.motion;
    if (current && (current === 'nod' || current === motion || motion === 'wing')) return;
    if (!host.getClientRects().length) return;
    rest();
    const start = performance.now();
    path.setAttribute('d', wingPath(0));
    host.dataset.motion = motion;
    function paint(now: number) {
      if (paintBrandMark(path, motion, now - start)) frame = requestAnimationFrame(paint);
      else rest();
    }
    frame = requestAnimationFrame(paint);
  }
  function schedule() {
    idle = window.setTimeout(() => {
      play('wing');
      schedule();
    }, 60_000 + Math.floor(Math.random() * 120_001));
  }
  const cancelHover = () => clearTimeout(hover);
  host.addEventListener('pointerenter', event => {
    if (event.pointerType === 'mouse' && !event.buttons) hover = window.setTimeout(() => play('tilt'), 160);
  }, {signal});
  for (const name of ['pointerleave', 'pointerdown', 'pointercancel']) {
    host.addEventListener(name, cancelHover, {signal});
  }
  const disconnect = observeCompletions(client, () => play('nod'));
  schedule();
  return () => {
    pointer.abort();
    disconnect();
    cancelHover();
    clearTimeout(idle);
    rest();
  };
}

export function useBrandMotion(launching: Readonly<Ref<boolean>>) {
  const client = useClientStore();
  const mark = ref<HTMLElement>();
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const events = new AbortController();
  const { signal } = events;
  const active = ref(false);

  function sync() {
    const field = document.activeElement;
    const editing = field instanceof HTMLElement && (field.isContentEditable ||
      field.matches('textarea,input:not([type=checkbox],[type=radio],[type=button],[type=submit],[type=range])'));
    active.value = !document.hidden && document.hasFocus() && !reduced.matches && !editing;
  }
  function pause() { active.value = false; }
  window.addEventListener('blur', pause, {signal});
  window.addEventListener('focus', sync, {signal});
  window.addEventListener('pagehide', pause, {signal});
  window.addEventListener('pageshow', sync, {signal});
  document.addEventListener('visibilitychange', sync, {signal});
  document.addEventListener('focusin', sync, {signal});
  document.addEventListener('focusout', () => queueMicrotask(sync), {signal});
  reduced.addEventListener('change', sync, {signal});
  onBeforeUnmount(() => events.abort());
  sync();

  // The image remains the layout anchor throughout launch. A new foreground
  // session starts with a fresh delay and no callbacks from the previous one.
  watch([mark, launching, active, () => client.snapshot?.runtime.sleeping === true],
    ([host, starting, enabled, sleeping], _, cleanup) => {
      if (host && !starting && enabled && !sleeping) cleanup(animateMark(host, client));
    }, {flush:'sync'});
  return mark;
}
