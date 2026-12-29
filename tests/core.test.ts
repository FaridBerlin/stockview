import { describe, expect, it } from 'vitest';
import { bestPlace, bodyWidth, distanceToRect, distanceToSegment, includeNear, indexToTime, partAt, placeColumn, spread, spreadWithin, timeToIndex } from '../src/geometry';
import { totalResult } from '../src/positions';
import { candlesFor, rangeFor, shownCandles } from '../src/ranges';
import type { Timeframe } from '../src/types';

describe('time and geometry', () => {
  const times = [0, 10, 20, 100, 110];

  it('converts between time and bar position, inside gaps and past both ends', () => {
    for (const t of [-20, 0, 5, 20, 60, 110, 140]) {
      expect(indexToTime(times, timeToIndex(times, t))).toBeCloseTo(t);
    }
    expect(timeToIndex(times, 60)).toBe(2.5);
    expect(timeToIndex(times, 130)).toBe(6);
  });

  it('measures distance to lines and to rectangle edges', () => {
    expect(distanceToSegment({ x: 5, y: 3 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(3);
    expect(distanceToSegment({ x: 13, y: 4 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(5);
    expect(distanceToRect({ x: 5, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 20 })).toBe(5);
  });
});

describe('labels', () => {
  it('moves apart only what overlaps', () => {
    expect(spread([10, 100], 16)).toEqual([10, 100]);
    expect(spread([10, 10], 16)).toEqual([2, 18]);
    expect(spread([], 16)).toEqual([]);
  });

  it('stay inside the chart when their prices are outside', () => {
    expect(spreadWithin([-500, 100, 900], 16, 300)).toEqual([10, 100, 290]);
    expect(spreadWithin([-500, -400], 16, 300)).toEqual([10, 26]);
    expect(spreadWithin([400, 500], 16, 300)).toEqual([274, 290]);
  });

  const chart = { width: 500, height: 300 };
  const box = (x: number, y: number, width = 10, height = 10) => ({ x, y, width, height });

  const column = (ys: number[], left: number, right: number, candles: ReturnType<typeof box>[] = []) =>
    placeColumn(ys.map((y) => ({ y, widths: [70, 40] })), 16, { left, right }, candles, chart);

  it('go to the right of a setup when nothing is there', () => {
    const { side, labels } = column([50, 100], 100, 200);
    expect(side).toBe('right');
    expect(labels.map((l) => [l.box.x, l.box.y, l.version])).toEqual([[206, 42, 0], [206, 92, 0]]);
  });

  it('move aside for candles', () => {
    const wall = (x: number) => box(x, 0, 10, 300);
    expect(column([50, 100], 100, 200, [210, 230, 250].map(wall)).side).toBe('left');
    // At the right edge there is no room.
    expect(column([50], 300, 480).side).toBe('left');
    // Candles on the line leave room above it.
    expect(column([50], 100, 200, [60, 80, 210, 230].map((x) => box(x, 49, 10, 4))).labels[0]!.box.y).toBe(32);
    // The short version covers fewer candles.
    expect(column([50], 100, 200, [24, 32, 40, 48, 248, 254, 260, 266].map(wall)).labels[0]).toMatchObject({ version: 1, covered: 0 });
  });

  it('keep the order of their prices and stay inside the chart', () => {
    for (const ys of [[-500, -400, 900, 910], [100, 101, 102, 103], [0, 5, 295, 300]]) {
      const candles = [10, 100, 110, 290].map((y, i) => box(200 + i * 20, y, 10, 12));
      const { labels } = column(ys, 100, 200, candles);
      labels.forEach(({ box: at }, i) => {
        expect(at.y >= 0 && at.y + 16 <= 300).toBe(true);
        if (i) expect(at.y).toBeGreaterThanOrEqual(labels[i - 1]!.box.y + 16);
      });
    }
  });

  it('do not jump for a small gain', () => {
    const places = [{ ...box(0, 0), penalty: 0 }, { ...box(50, 0), penalty: 0 }];
    expect(bestPlace(places, [box(0, 0)], [], 0)).toEqual(expect.objectContaining({ index: 0, covered: 1 }));
    expect(bestPlace(places, [box(0, 0), box(5, 0)], [], 0)!.index).toBe(1);
    expect(bestPlace(places, [], places)).toBeUndefined();
  });
});

describe('positions', () => {
  it('totals profit and skips stocks without a price', () => {
    const total = totalResult([
      { id: '1', symbol: 'A', shares: 10, buyPrice: 5 },
      { id: '2', symbol: 'B', shares: 2, buyPrice: 25 },
      { id: '3', symbol: 'C', shares: 1, buyPrice: 99 },
    ], new Map([['A', 7], ['B', 20]]));
    expect(total).toEqual({ value: 110, cost: 100, profit: 10, percent: 10 });
  });
});

describe('ranges', () => {
  const day = { timeframes: ['5m', '15m'] as Timeframe[] };
  const week = { timeframes: ['1D'] as Timeframe[] };

  it('keeps the range if a method works on it', () => {
    for (const range of ['1h', '4h', '8h', '1D', '1W'] as const) expect(rangeFor(day, range)).toBe(range);
    expect(rangeFor(day, '6M')).toBe('1D');
    expect(rangeFor(week, '6M')).toBe('6M');
    expect(rangeFor(week, '4h')).toBe('6M');
  });

  it('uses finer candles for one hour unless a method needs others', () => {
    expect(candlesFor('1h', null)).toBe('1m');
    expect(candlesFor('1h', day)).toBe('5m');
    expect(candlesFor('1W', day)).toBe('15m');
  });
});

describe('candle shape', () => {
  it('shows candles whose distance is close to the usual one', () => {
    expect(shownCandles('4h', '5m', 400)).toBe('5m');
    expect(shownCandles('4h', '5m', 880)).toBe('2m');
    expect(shownCandles('4h', '5m', 1590)).toBe('1m');
    expect(shownCandles('1D', '5m', 1590)).toBe('2m');
    expect(shownCandles('1W', '15m', 1590)).toBe('15m');
    expect(shownCandles('1W', '15m', 3300)).toBe('5m');
    expect(shownCandles('6M', '1D', 3300)).toBe('1D');
    // A method on one hour is calculated from 5-minute candles, and without one from 1-minute candles.
    expect(shownCandles('1h', '5m', 1590)).toBe('1m');
    expect(shownCandles('1h', '1m', 1590)).toBe('1m');
    expect(shownCandles('4h', '5m', 0)).toBe('5m');
  });

  it('keeps bodies slim when there are few candles', () => {
    expect(bodyWidth(8)).toBeCloseTo(6.65, 1);
    expect(bodyWidth(26)).toBe(14);
    expect(bodyWidth(60)).toBe(30);
    for (let spacing = 1; spacing < 80; spacing += 0.5) {
      expect(bodyWidth(spacing)).toBeLessThanOrEqual(Math.max(1, spacing + 0.5));
      expect(bodyWidth(spacing + 0.5)).toBeGreaterThanOrEqual(bodyWidth(spacing));
    }
  });

  it('fits a price only while the candles stay tall', () => {
    expect(includeNear(100, 106, [103, 109, 97])).toEqual([100, 109]);
    expect(includeNear(100, 106, [101, 150])).toEqual([100, 106]);
    expect(includeNear(100, 106, [98, 108])).toEqual([98, 108]);
  });

  it('finds the part of a method that applies at a time', () => {
    expect([5, 10, 15, 30].map((time) => partAt([10, 20, 30], time))).toEqual([0, 0, 0, 2]);
  });
});
