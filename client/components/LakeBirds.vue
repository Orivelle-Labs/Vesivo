<script setup lang="ts">
import { computed, inject } from 'vue';
import { launchDuration, launchTime } from '../composables/useLaunch';
import { ease, flightStart, progress } from '../launch-mark';

// The resting strokes use overview-lake.svg's coordinates and horizontal fade.
const flock = [
  { x: 391, y: 38, left: [-9,-4,-4,-4], right: [2,-5,9,-7] },
  { x: 366, y: 46, left: [-7,-2,-3,-3], right: [2,-3,6,-4] },
  { x: 417, y: 47, left: [-6,-3,-2,-3], right: [3,-4,6,-4] },
];
const time = inject(launchTime, undefined);
const flockStart = flightStart + 372;
const flight = computed(() => Math.max(0, (time?.value ?? launchDuration) - flockStart));
const birds = computed(() => flock.map(({ x, y, left, right }, i) => {
  const p = progress(flight.value, i * 23, 330 + i * 20);
  const drift = (1 - p) ** 3;
  const lift = Math.sin(Math.PI * p);
  const wing = Math.sin(2 * Math.PI * p) * lift * 4.4;
  const [lx, ly, ax, ay] = left, [bx, by, rx, ry] = right;
  return {
    x: x - drift * (27 - i * 4),
    y: y - 4.1 * lift + 2 * drift,
    opacity: (.68 + .32 * (x / 800 - .36) / .25) * ease(p, 0, .5),
    path: `M${lx} ${ly - wing} Q${ax} ${ay - wing * .42} 0 0 Q${bx} ${by - wing * .44} ${rx} ${ry - wing}`,
  };
}));
</script>

<template>
  <svg viewBox="0 0 800 190" preserveAspectRatio="none" fill="none" stroke="#486a80" stroke-linecap="round">
    <path v-for="(bird, i) in birds" :key="i" :d="bird.path" :opacity="bird.opacity"
      :transform="`translate(${bird.x} ${bird.y})`" stroke-width="1.45" />
  </svg>
</template>
