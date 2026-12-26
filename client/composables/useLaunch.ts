import { computed, onBeforeUnmount, onMounted, provide, ref, watchEffect, type InjectionKey, type Ref } from 'vue';
import { useRoute } from 'vue-router';
import { useClientStore } from '../stores/client';
import { createMarkRenderer, ease, markFormedAt, remaining } from '../launch-mark';

// The hold adds wall time without advancing the animation clock.
const logoHold = 250;
export const launchDuration = 1400;
export const launchTime: InjectionKey<Readonly<Ref<number>>> = Symbol('launchTime');

// Use one clock for the mark and the real window. An account snapshot can
// remount the overview partway through the reveal.
function reveal(ms: number) {
  const props: Record<string, string> = {
    '--launch-rail': String(ease(ms, 921, 1010)),
    '--launch-word': String(ease(ms, 983, 1095)),
    '--launch-word-x': 4 * remaining(ms, 983, 1095) + 'px',
    '--launch-nav': String(ease(ms, 1000, 1167)),
    '--launch-lake': String(ease(ms, 994, 1212)),
    '--launch-hello': String(ease(ms, 1054, 1244)),
    '--launch-footer': String(ease(ms, 1175, launchDuration)),
  };
  const cards = [[1070, 1300], [1098, 1330], [1130, 1360], [1157, 1394]];
  cards.forEach(([start, end], i) => {
    props['--launch-card-' + i] = String(ease(ms, start, end));
    props['--launch-rise-' + i] = 8 * remaining(ms, start, end) + 'px';
  });
  return props;
}

export function useLaunch() {
  const client = useClientStore();
  const route = useRoute();
  const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
  const canvas = ref<HTMLCanvasElement>();
  const cold = client.nativeAvailable && !document.hidden && !motion.matches
    && (!location.hash || location.hash === '#/');
  const time = ref(cold ? 0 : launchDuration);
  const launching = computed(() => time.value < launchDuration);
  if (!cold) return { launching, canvas };

  provide(launchTime, time);
  const events = new AbortController();
  let frame = 0, timeout = 0;
  let root: HTMLElement | null = null;
  function finish() {
    time.value = launchDuration;
    events.abort();
    cancelAnimationFrame(frame);
    clearTimeout(timeout);
    if (root) {
      root.style.removeProperty('--launch-wash');
      for (const key of Object.keys(reveal(launchDuration))) root.style.removeProperty(key);
      root = null;
    }
  }

  watchEffect(() => {
    if (launching.value && (client.transitionRequired || client.error || (route.name && route.name !== 'overview'))) finish();
  });
  onBeforeUnmount(finish);
  onMounted(() => {
    const mark = canvas.value;
    const ctx = mark?.getContext('2d');
    const logo = mark?.parentElement?.querySelector<HTMLImageElement>('.vs-brand-symbol');
    const target = logo?.getBoundingClientRect();
    if (!mark || !ctx || !target?.width || !target.height || !launching.value) return finish();
    root = mark.parentElement;
    const options = { capture: true, signal: events.signal };
    for (const name of ['pointerdown', 'keydown', 'blur', 'resize', 'pagehide']) {
      window.addEventListener(name, finish, options);
    }
    document.addEventListener('visibilitychange', finish, options);
    motion.addEventListener('change', finish, options);

    const paintMark = createMarkRenderer(ctx, target);
    const start = performance.now();
    function paint(now: number) {
      const elapsed = Math.max(0, now - start);
      // Pause the shared timeline on the complete logo, including the backdrop
      // and overview, then resume the flight at its original speed.
      const ms = elapsed < markFormedAt ? elapsed : Math.max(markFormedAt, elapsed - logoHold);
      if (!root || ms >= launchDuration) return finish();
      paintMark(ms);
      if (ms > markFormedAt) root.style.setProperty('--launch-wash', String(1 - ease(ms, markFormedAt, 1015)));
      if (ms >= 921) {
        for (const [key, value] of Object.entries(reveal(ms))) root.style.setProperty(key, value);
      }
      time.value = ms;
      frame = requestAnimationFrame(paint);
    }
    // The WebView can suspend animation frames while the app is occluded.
    timeout = window.setTimeout(finish, launchDuration + logoHold + 150);
    paint(start);
  });
  return { launching, canvas };
}
