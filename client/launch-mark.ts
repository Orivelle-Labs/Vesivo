// The mark uses the same 320 × 320 coordinate space as vesivo-mark.svg.
type Point = [number, number];
type Curve = [Point, Point, Point, Point];

const peakAt = 153;
const downstrokeAt = 350;
const glideAt = 500;
const morphDuration = 404;
const formedAt = glideAt + morphDuration;
export const flightStart = formedAt + 250;
const handoffAt = flightStart + 350;

export function progress(ms: number, start: number, end: number) {
  return Math.max(0, Math.min(1, (ms - start) / (end - start)));
}
export function ease(ms: number, start: number, end: number) {
  const t = progress(ms, start, end);
  return t * t * (3 - 2 * t);
}
export function remaining(ms: number, start: number, end: number) {
  return (1 - progress(ms, start, end)) ** 3;
}

function mix(a: Point, b: Point, t: number): Point {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
}
function morph(a: Curve, b: Curve, t: number): Curve {
  return [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t), mix(a[3], b[3], t)];
}

// Split a cubic without moving its outline. Both wingtips and the central
// fold keep their correspondence as the wings open into the bubble.
function split([a, b, c, d]: Curve, t: number): [Curve, Curve] {
  const ab = mix(a, b, t), bc = mix(b, c, t), cd = mix(c, d, t);
  const x = mix(ab, bc, t), y = mix(bc, cd, t), z = mix(x, y, t);
  return [[a, ab, x, z], [z, y, cd, d]];
}
function thirds(curve: Curve, first = .39): Curve[] {
  const [left, rest] = split(curve, first);
  return [left, ...split(rest, (.61 - first) / (1 - first))];
}
function wings(p: Point[]): Curve[] {
  const curve = (i: number): Curve => [p[i], p[i + 1], p[i + 2], p[(i + 3) % p.length]];
  return [curve(0), curve(3), ...split(curve(6), .47), ...split(curve(9), .51),
    curve(12), ...thirds(curve(15), .30), curve(18)];
}

// Clockwise from the left tip, along the upper edges and back underneath.
const low: Point[] = [
  [82,168], [109,164], [137,169], [157,186], [180,162], [215,150], [244,151],
  [254,152], [254,163], [244,164], [214,167], [189,181], [168,205],
  [162,213], [152,213], [146,206], [131,191], [106,181], [81,180], [72,179], [73,169],
];
const high: Point[] = [
  [53,102], [93,104], [128,134], [153,165], [171,126], [209,75], [252,62],
  [266,57], [271,70], [259,78], [217,106], [189,145], [168,194],
  [161,207], [147,207], [139,196], [113,160], [92,134], [49,119], [37,114], [39,101],
];
const spread: Point[] = [
  [25,131], [76,121], [124,139], [155,167], [186,130], [231,102], [294,104],
  [307,105], [309,118], [296,120], [235,129], [196,156], [168,192],
  [160,203], [149,203], [141,195], [111,166], [77,148], [26,147], [14,146], [13,133],
];
const glide = wings(spread);

// Move each tip and its tangent handles together. The shoulders lead the
// tips by up to 23ms, tapering the motion to zero at the central fold.
const tipWeight = [1,.62,.17,0,.17,.62,1, 1,1,1,.62,.17,0, 0,0,0,.17,.62,1,1,1];
const stroke = high.map((point, i) => {
  const weight = tipWeight[i];
  const lead = (1 - weight) * 23;
  const tip = i >= 4 && i <= 11 ? 6 : 0;
  // Overshoot the original arc by 15% at each end, then settle into the glide.
  const extra = .15 * (spread[tip][1] - high[tip][1]);
  return {
    peak: peakAt - lead, bottom: downstrokeAt - lead,
    topY: point[1] - extra * weight, bottomY: spread[i][1] + extra * weight * weight,
    follow: 1 - (1 - weight) ** 3,
  };
});

function flap(ms: number) {
  const rising = ms < peakAt;
  const t = rising ? ease(ms, -35, peakAt) : ease(ms, peakAt, glideAt);
  const points = high.map((point, i) => {
    const p = rising ? mix(low[i], point, t) : mix(point, spread[i], t);
    const { peak, bottom, topY, bottomY, follow } = stroke[i];
    if (!follow) return p;
    let y;
    if (ms < peak) y = low[i][1] + (topY - low[i][1]) * ease(ms, -35, peak);
    else if (ms < bottom) y = topY + (bottomY - topY) * ease(ms, peak, bottom);
    else y = bottomY + (spread[i][1] - bottomY) * ease(ms, bottom, glideAt);
    p[1] += (y - p[1]) * follow;
    return p;
  });
  return wings(points);
}

const bubble: Curve[] = [
  [[80,55],[106,55],[133,55],[160,55]],
  [[160,55],[187,55],[214,55],[241,55]],
  [[241,55],[254,55],[266,60],[275,69]],
  [[275,69],[288,79],[296,94],[296,111]],
  [[296,111],[296,140],[296,170],[296,199]],
  [[296,199],[296,230],[271,255],[240,255]],
  [[240,255],[195,255],[150,255],[105,255]],
  [[105,255],[88,255],[66,255],[52,247]],
  [[52,247],[35,237],[24,219],[24,199]],
  [[24,199],[24,170],[24,140],[24,111]],
  [[24,111],[24,80],[49,55],[80,55]],
];
const tail: Curve[] = [
  [[105,255],[87,267+2/3],[69,280+1/3],[51,293]],
  [[51,293],[46+1/3,296+1/3],[44+1/3,295+1/3],[45,290]],
  [[45,290],[47+1/3,275+2/3],[49+2/3,261+1/3],[52,247]],
];

// Align the two tangent handles during the fold, retaining their lengths.
function smoothJoint(left: Curve, right: Curve, weight: number) {
  if (!weight) return;
  const [x, y] = right[0];
  const r = Math.hypot(x - left[2][0], y - left[2][1]);
  const s = Math.hypot(right[1][0] - x, right[1][1] - y);
  const dx = (x - left[2][0]) / r + (right[1][0] - x) / s;
  const dy = (y - left[2][1]) / r + (right[1][1] - y) / s;
  const length = Math.hypot(dx, dy);
  if (!length) return;
  left[2] = mix(left[2], [x - r * dx / length, y - r * dy / length], weight);
  right[1] = mix(right[1], [x + s * dx / length, y + s * dy / length], weight);
}

function outline(pose: Curve[], morphMs: number) {
  const open = ease(morphMs, 0, 332);
  const curves = bubble.map((end, i) => morph(pose[i], end, open));
  const crown = ease(morphMs, 48, 252);
  const joint = curves[0][3];
  joint[1] += .47 * crown * ((curves[0][0][1] + curves[1][3][1]) / 2 - joint[1]);
  curves[1][0] = joint;
  curves.forEach((curve, i) => smoothJoint(curves.at(i - 1)!, curve, i === 1 ? crown : 4 * open * (1 - open)));
  const tip = ease(morphMs, 185, morphDuration);
  curves.splice(7, 1, ...thirds(curves[7]).map((c, i) => morph(c, tail[i], tip)));
  return curves;
}

// The crease starts with zero area. Its long arm eventually clears the rim.
const fold: Point[] = [
  [269,115], [217,123], [184,149], [154,180], [126,154], [90,137], [52,140],
  [52,140], [52,140], [52,140], [90,137], [126,154], [154,180],
  [154,180], [154,180], [154,180], [184,149], [217,123], [269,115], [269,115], [269,115], [269,115],
];
const check: Point[] = [
  [241,55], [207,93], [179,126], [151,162], [131,140], [116,124], [100,124],
  [81,124], [72,139], [84,151], [100,166], [115,185], [129,202],
  [141,217], [162,217], [174,199], [207,152], [236,109], [275,69], [292,50], [256,37], [241,55],
];

function drawLaunchMark(ctx: CanvasRenderingContext2D, ms: number) {
  ctx.clearRect(0, 0, 320, 320);
  const morphMs = ms - glideAt;
  const curves = outline(ms < glideAt ? flap(ms) : glide, morphMs);
  ctx.fillStyle = '#0b4a80';
  ctx.beginPath();
  ctx.moveTo(...curves[0][0]);
  for (const [, a, b, end] of curves) ctx.bezierCurveTo(...a, ...b, ...end);
  ctx.fill();
  if (morphMs <= 34) return;
  const opening = ease(morphMs, 34, 359);
  const reach = .6 + .4 * ease(morphMs, 8, 176);
  const points = fold.map((p, i) => mix([154, 179], mix(p, check[i], opening), reach));
  ctx.globalCompositeOperation = 'destination-out';
  ctx.beginPath();
  ctx.moveTo(...points[0]);
  for (let i = 1; i < points.length; i += 3) ctx.bezierCurveTo(...points[i], ...points[i + 1], ...points[i + 2]);
  ctx.fill();
  ctx.globalCompositeOperation = 'source-over';
}

export function createMarkRenderer(ctx: CanvasRenderingContext2D, target: DOMRect) {
  const mark = ctx.canvas;
  const size = mark.clientWidth;
  const x = innerWidth / 2, y = innerHeight / 2 - 17;
  const dx = target.x + target.width / 2 - x;
  const dy = target.y + target.height / 2 - y;
  ctx.scale(mark.width / 320, mark.height / 320);

  return (ms: number) => {
    if (ms >= handoffAt) {
      mark.hidden = true;
      return;
    }
    const u = ease(ms, flightStart, handoffAt);
    const lift = 15 * remaining(ms, 0, 235) - 5 * Math.sin(ease(ms, 52, glideAt + 76) * Math.PI);
    const top = y + dy * u - 59 * 4 * u * (1 - u) + lift;
    const width = size + (target.width - size) * u - 32 * remaining(ms, 0, 215);
    mark.style.transform = `translate3d(${x + dx * u - size / 2}px,${top - size / 2}px,0) scale(${width / size})`;
    mark.style.opacity = String(1 - .5 * remaining(ms, 0, 135));
    if (ms < formedAt) drawLaunchMark(ctx, ms);
    else if (!mark.classList.contains('formed')) {
      // Use the actual logo for the hold and flight, down to the last pixel.
      ctx.clearRect(0, 0, 320, 320);
      mark.classList.add('formed');
    }
  };
}
