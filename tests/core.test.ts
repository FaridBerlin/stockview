import { describe, expect, it } from 'vitest';
import { besideBox, distanceToRect, distanceToSegment, indexToTime, spread, timeToIndex } from '../src/geometry';
import { totalResult } from '../src/positions';
import { candlesFor, rangeFor } from '../src/ranges';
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

  it('stay inside the chart beside a setup', () => {
    expect(besideBox(100, 200, 70, 500)).toBe(206);
    expect(besideBox(300, 480, 70, 500)).toBe(224);
    // It started before the left edge and reaches the right one, or ended just before the left edge.
    expect(besideBox(-300, 480, 70, 500)).toBe(6);
    expect(besideBox(-300, -10, 70, 500)).toBe(6);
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
