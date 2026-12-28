/**
 * The chart places bars by index, not by time. These two functions convert
 * between them, including between bars and beyond either end, so a drawing made
 * on one timeframe lands in the right place on another.
 */
export function timeToIndex(times: number[], time: number): number {
  const n = times.length;
  if (n < 2) return 0;
  if (time <= times[0]!) return (time - times[0]!) / typicalStep(times);
  if (time >= times[n - 1]!) return n - 1 + (time - times[n - 1]!) / typicalStep(times);
  let lo = 0;
  let hi = n - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (times[mid]! <= time) lo = mid;
    else hi = mid;
  }
  return lo + (time - times[lo]!) / (times[hi]! - times[lo]!);
}

export function indexToTime(times: number[], index: number): number {
  const n = times.length;
  if (n < 2) return times[0] ?? 0;
  if (index <= 0) return times[0]! + index * typicalStep(times);
  if (index >= n - 1) return times[n - 1]! + (index - n + 1) * typicalStep(times);
  const i = Math.floor(index);
  return times[i]! + (index - i) * (times[i + 1]! - times[i]!);
}

function typicalStep(times: number[]): number {
  // Consecutive bars can span a night or weekend, so take the shortest recent gap.
  let step = Infinity;
  for (let i = Math.max(1, times.length - 10); i < times.length; i++) {
    step = Math.min(step, times[i]! - times[i - 1]!);
  }
  return step;
}

export interface XY {
  x: number;
  y: number;
}

export function distanceToSegment(p: XY, a: XY, b: XY): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len2 = dx * dx + dy * dy;
  const t = len2 ? Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2)) : 0;
  return Math.hypot(p.x - a.x - t * dx, p.y - a.y - t * dy);
}

/** Distance to the nearest edge; the inside of a rectangle does not count as a hit. */
export function distanceToRect(p: XY, a: XY, b: XY): number {
  const c = { x: b.x, y: a.y };
  const d = { x: a.x, y: b.y };
  return Math.min(
    distanceToSegment(p, a, c), distanceToSegment(p, c, b),
    distanceToSegment(p, b, d), distanceToSegment(p, d, a),
  );
}

/** Moves positions apart until neighbours are at least `gap` apart. They must be in ascending order. */
export function spread(positions: number[], gap: number): number[] {
  const placed: number[] = [];
  for (const position of positions) {
    placed.push(Math.max(position, (placed.at(-1) ?? -Infinity) + gap));
  }
  // Keeps the group centred on where it was, instead of pushing everything down.
  const shift = placed.reduce((sum, p, i) => sum + p - positions[i]!, 0) / (placed.length || 1);
  return placed.map((p) => p - shift);
}

/** Where labels next to a box start: on its right, else on its left, but always inside the chart. */
export function besideBox(left: number, right: number, length: number, chartWidth: number): number {
  const gap = 6;
  const x = right + gap + length < chartWidth ? right + gap : left - gap - length;
  // Reaches here when the box starts before the left edge. Then the labels go on top of it.
  return Math.max(x, gap);
}
