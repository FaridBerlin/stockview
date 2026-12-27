import { describe, expect, it } from 'vitest';
import { distanceToRect, distanceToSegment, indexToTime, spread, timeToIndex } from '../src/geometry';
import { totalResult } from '../src/positions';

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
