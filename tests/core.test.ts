import { describe, expect, it } from 'vitest';
import { besideBox, bodyWidth, distanceToRect, distanceToSegment, firstFree, includeNear, indexToTime, partAt, spread, spreadWithin, timeToIndex } from '../src/geometry';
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

  it('finds room for a name', () => {
    const box = (x: number, y: number) => ({ x, y, width: 10, height: 10 });
    expect(firstFree([box(0, 0), box(5, 12), box(20, 0)], [box(5, 5)])).toEqual(box(20, 0));
    expect(firstFree([box(0, 0)], [box(10, 0)])).toEqual(box(0, 0));
    expect(firstFree([box(0, 0)], [box(9, 9)])).toBeUndefined();
  });
});
