import { onBeforeUnmount, ref, watch, type Ref } from 'vue';
import { useClientStore } from '../stores/client';

export function useBrandMotion(launching: Readonly<Ref<boolean>>) {
  const client = useClientStore();
  const mark = ref<HTMLElement>();
  // A shallow ref in a multi-source watch would force cleanup on every
  // snapshot, even when the sleeping flag did not change.
  const renderer = ref<typeof import('../brand-mark').animateMark>();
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
  watch([mark, launching, active, () => client.snapshot?.runtime.sleeping === true, renderer],
    ([host, starting, enabled, sleeping, animate], _, cleanup) => {
      if (!host || starting || !enabled || sleeping) return;
      if (animate) cleanup(animate(host, client));
      else void import('../brand-mark').then(module => {
        renderer.value = module.animateMark;
      }).catch(() => {
        // The original image still works if the optional animation cannot load.
      });
    }, {flush:'sync'});
  return mark;
}
