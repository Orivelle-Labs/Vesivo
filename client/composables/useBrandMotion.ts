import { onBeforeUnmount, ref, watch } from 'vue';

export interface BrandMotionOptions {
  disabled?: boolean;
  opening?: number;
  observeCompletions?: (done: () => void) => () => void;
}

export function useBrandMotion(options: BrandMotionOptions) {
  const mark = ref<HTMLElement>();
  // A shallow ref in a multi-source watch would force cleanup on every
  // snapshot, even when the sleeping flag did not change.
  const renderer = ref<typeof import('../brand-mark').animateMark>();
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
  const events = new AbortController();
  const { signal } = events;
  const active = ref(false);
  let lastOpening = 0;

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
  watch([mark, active, () => options.disabled === true, () => options.opening, renderer],
    ([host, enabled, disabled, opening, animate], _, cleanup) => {
      if (!host || !enabled || disabled || opening === 0) return;
      if (!animate) {
        void import('../brand-mark').then(module => {
          renderer.value = module.animateMark;
        }).catch(() => {
          // The original image still works if the optional animation cannot load.
        });
        return;
      }
      const motion = animate(host);
      const disconnect = options.observeCompletions?.(motion.nod);
      // A preloaded popover is reused. Its open event can precede focus or the renderer.
      if (opening && opening !== lastOpening) {
        lastOpening = opening;
        motion.wing();
      }
      cleanup(() => {
        disconnect?.();
        motion.stop();
      });
    }, {flush:'sync'});
  return mark;
}
