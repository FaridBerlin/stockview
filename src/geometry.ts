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

/** Like `spread`, with every label inside a chart of the given height. */
export function spreadWithin(positions: number[], gap: number, height: number): number[] {
  const edge = gap / 2 + 2;
  const placed = spread(positions.map((p) => Math.min(Math.max(p, edge), height - edge)), gap);
  for (let i = 0; i < placed.length; i++) placed[i] = Math.max(placed[i]!, i ? placed[i - 1]! + gap : edge);
  for (let i = placed.length - 1; i >= 0; i--) placed[i] = Math.min(placed[i]!, i + 1 < placed.length ? placed[i + 1]! - gap : height - edge);
  return placed;
}

export interface Box { x: number; y: number; width: number; height: number }

/** A place for a label. The penalty says how much worse it is than the best place would be. */
export interface Place extends Box { penalty: number }

const overlap = (a: Box, b: Box) =>
  a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** A label stays where it was, unless another place is this much better. Otherwise it would flicker. */
const LOYALTY = 1.5;

/**
 * The place that covers the fewest candles without touching another label, as its position in the
 * list, and how many candles it covers. Nothing if every place touches a label.
 */
export function bestPlace(places: Place[], candles: Box[], labels: Box[], before?: number): { index: number; covered: number; cost: number } | undefined {
  let best: { index: number; covered: number; cost: number } | undefined;
  places.forEach((place, index) => {
    if (labels.some((label) => overlap(place, label))) return;
    const covered = candles.filter((candle) => overlap(place, candle)).length;
    const cost = covered + place.penalty - (index === before ? LOYALTY : 0);
    if (!best || cost < best.cost) best = { index, covered, cost };
  });
  return best;
}

export interface Placed { box: Box; version: number; covered: number }

/**
 * Places a setup's labels in one column to its right or left, in the order of their prices.
 * Each label has a price's position and the widths of its versions, longest text first.
 */
export function placeColumn(
  labels: { y: number; widths: number[] }[], height: number, setup: { left: number; right: number },
  candles: Box[], chart: { width: number; height: number }, before?: 'left' | 'right',
): { side: 'left' | 'right'; labels: Placed[] } {
  const gap = 6;
  const ys = spreadWithin(labels.map((l) => l.y), height + 1, chart.height);
  const column = (side: 'left' | 'right') => {
    let cost = (side === 'left' ? 0.3 : 0) - (side === before ? LOYALTY : 0);
    const placed: Placed[] = [];
    labels.forEach(({ widths }, i) => {
      const places = widths.flatMap((width, version) => {
        const x = side === 'right' ? setup.right + gap : setup.left - gap - width;
        const inside = Math.max(0, Math.min(x, chart.width - width));
        // Next to the line, or just above or below it if that leaves room for the next label.
        const shifts = [0, -height / 2 - 2, height / 2 + 2].filter((shift) => shift <= 0 || ys[i]! + shift + height <= (ys[i + 1] ?? Infinity));
        return shifts.map((shift) => ({
          x: inside, y: Math.max(0, Math.min(ys[i]! + shift - height / 2, chart.height - height)), width, height, version,
          // Text that is left out counts like three candles, and a label on top of its own setup like four.
          penalty: version * 3 + (shift ? 0.5 : 0) + (inside === x ? 0 : 4),
        }));
      }).filter((p) => p.y >= (placed.at(-1)?.box.y ?? -height) + height);
      const best = bestPlace(places, candles, placed.map((p) => p.box));
      const { version, penalty, ...box } = places[best?.index ?? 0] ?? { x: 0, y: ys[i]! - height / 2, width: widths[0]!, height, version: 0, penalty: 0 };
      placed.push({ box, version, covered: best?.covered ?? 1 });
      cost += best?.cost ?? 10 + penalty;
    });
    return { side, cost, labels: placed };
  };
  const [right, left] = [column('right'), column('left')];
  return left.cost < right.cost ? left : right;
}

/** The position of the last part that applies at a time, or of the first one if none does yet. */
export function partAt(starts: number[], time: number): number {
  const next = starts.findIndex((start) => start > time);
  return next < 0 ? starts.length - 1 : Math.max(next - 1, 0);
}

/** Above this width, candles look like blocks. */
const SLIM = 14;

/** How wide to draw a candle when bars are `spacing` apart. */
export function bodyWidth(spacing: number): number {
  if (spacing < 2.5) return 1;
  if (spacing < 4) return 3;
  // The gap grows from nothing to a fifth of the space.
  const usual = spacing * (1 - (0.4 / Math.PI) * Math.atan(spacing - 4));
  return Math.min(usual, Math.max(SLIM, spacing / 2));
}

/** Widens a price range by the prices that are near, so that the range itself keeps at least 60% of the height. */
export function includeNear(low: number, high: number, prices: number[]): [number, number] {
  const limit = (high - low) / 0.6;
  const distance = (price: number) => Math.max(low - price, price - high);
  let [min, max] = [low, high];
  for (const price of [...prices].sort((a, b) => distance(a) - distance(b))) {
    const [nextMin, nextMax] = [Math.min(min, price), Math.max(max, price)];
    if (nextMax - nextMin <= limit) [min, max] = [nextMin, nextMax];
  }
  return [min, max];
}
