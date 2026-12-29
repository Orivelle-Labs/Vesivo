import type { useClientStore } from './stores/client';
import { observeCompletions } from './completion-feedback';
import { ease } from './launch-mark.ts';

const poses = {
  wing: [[0,0], [120,-.23], [306,1], [514,-.13], [680,0]],
  tilt: [[0,0], [185,1], [326,.94], [540,0]],
  nod:  [[0,0], [70,-.18], [197,1], [339,-.15], [440,0]],
} as const;
type BrandMotion = keyof typeof poses;

// The outer bubble and the opening at the top right stay fixed. At rest
// the negative space matches the original vesivo-mark.svg exactly.
function wingPath(w: number) {
  return [
    'M80 55H241',
    'C',207-13*w,93-4*w,179-8*w,126-8*w,151,162-6*w,
    'C',131-3*w,140-17*w,116-8*w,124-30*w,100-11*w,124-32*w,
    'C',81-11*w,124-34*w,72-11*w,139-34*w,84-11*w,151-31*w,
    'C',100-10*w,166-27*w,115-5*w,185-16*w,129,202-6*w,
    'C',141,217-6*w,162,217-6*w,174,199-6*w,
    'C',207-4*w,152-8*w,236-13*w,109-5*w,275,69,
    'C288 79 296 94 296 111V199C296 230 271 255 240 255H105L51 293Q44 298 45 290L52 247C35 237 24 219 24 199V111C24 80 49 55 80 55Z',
  ].join(' ');
}

function paintBrandMark(path: SVGPathElement, motion: BrandMotion, ms: number) {
  const frames = poses[motion];
  for (let i = 1; i < frames.length; i++) {
    const [end, b] = frames[i];
    if (ms >= end) continue;
    const [start, a] = frames[i - 1];
    const v = a + (b - a) * ease(ms, start, end);
    if (motion === 'wing') path.setAttribute('d', wingPath(v));
    else {
      const tilt = motion === 'tilt' ? v : 0;
      const nod = motion === 'nod' ? v : 0;
      path.setAttribute('transform', `translate(${160 + 7*tilt} ${215 - 11*tilt + 13*nod}) rotate(${7*tilt + 1.6*nod}) scale(${1 + .028*nod} ${1 - .09*nod}) translate(-160 -215)`);
    }
    return true;
  }
  return false;
}

export function animateMark(host: HTMLElement, client: ReturnType<typeof useClientStore>) {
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
