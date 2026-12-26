import { computed, onBeforeUnmount, onMounted, provide, ref, watchEffect, type InjectionKey, type Ref } from 'vue';
import { useRoute } from 'vue-router';
import { useClientStore } from '../stores/client';
import { createMarkRenderer, ease, flightStart, remaining } from '../launch-mark';

const railStart = 263;
const revealDuration = 742;
export const launchDuration = flightStart + revealDuration;
export const launchTime: InjectionKey<Readonly<Ref<number>>> = Symbol('launchTime');

// All reveal cues are relative to the start of the flight. An account
// snapshot can remount the overview partway through the reveal.
function reveal(ms: number) {
  const props: Record<string, string> = {
    '--launch-rail': String(ease(ms, railStart, 352)),
    '--launch-word': String(ease(ms, 325, 437)),
    '--launch-word-x': 4 * remaining(ms, 325, 437) + 'px',
    '--launch-nav': String(ease(ms, 342, 509)),
    '--launch-lake': String(ease(ms, 336, 554)),
    '--launch-hello': String(ease(ms, 396, 586)),
    '--launch-footer': String(ease(ms, 517, revealDuration)),
  };
  const cards = [[412, 642], [440, 672], [472, 702], [499, 736]];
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
      for (const key of Object.keys(reveal(revealDuration))) root.style.removeProperty(key);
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
      const ms = Math.max(0, now - start);
      if (!root || ms >= launchDuration) return finish();
      paintMark(ms);
      const flightMs = ms - flightStart;
      if (flightMs > 0) root.style.setProperty('--launch-wash', String(1 - ease(flightMs, 0, 357)));
      if (flightMs >= railStart) {
        for (const [key, value] of Object.entries(reveal(flightMs))) root.style.setProperty(key, value);
      }
      time.value = ms;
      frame = requestAnimationFrame(paint);
    }
    // The WebView can suspend animation frames while the app is occluded.
    timeout = window.setTimeout(finish, launchDuration + 150);
    paint(start);
  });
  return { launching, canvas };
}
