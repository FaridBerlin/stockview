import type { MethodInfo, Range, Timeframe } from './types';

/**
 * What each button above the chart shows. Methods and average lines are calculated from `candles`.
 * On a wide chart, finer candles are shown, so that they keep their usual shape.
 */
export const RANGES: { id: Range; label: string; candles: Timeframe; finer: Timeframe[]; minutes: number }[] = [
  { id: '1h', label: 'Last hour', candles: '1m', finer: ['1m'], minutes: 60 },
  { id: '4h', label: 'Last 4 hours', candles: '5m', finer: ['2m', '1m'], minutes: 240 },
  { id: '8h', label: 'Last 8 hours', candles: '5m', finer: ['2m', '1m'], minutes: 480 },
  { id: '1D', label: 'Last trading day', candles: '5m', finer: ['2m', '1m'], minutes: 390 },
  { id: '1W', label: 'Last week', candles: '15m', finer: ['5m'], minutes: 5 * 390 },
  { id: '6M', label: 'Last 6 months', candles: '1D', finer: [], minutes: 126 * 390 },
];

export const CANDLE_NAMES: Record<Timeframe, string> = {
  '1m': '1-minute candles',
  '2m': '2-minute candles',
  '5m': '5-minute candles',
  '15m': '15-minute candles',
  '1D': 'Daily candles',
};

/** What a range is calculated from. A trading method that needs others gets them, if they still fit the range. */
export function candlesFor(range: Range, method: Pick<MethodInfo, 'timeframes'> | null): Timeframe {
  const usual = RANGES.find((r) => r.id === range)!.candles;
  if (method && usual === '1m' && method.timeframes.includes('5m')) return '5m';
  return usual;
}

/** The given range if a method works on it, or else the one that suits the method. */
export function rangeFor(method: Pick<MethodInfo, 'timeframes'>, range: Range): Range {
  if (method.timeframes.includes(candlesFor(range, method))) return range;
  return method.timeframes.includes('1D') ? '6M' : '1D';
}

/** How many minutes of trading one candle covers. */
export const MINUTES: Record<Timeframe, number> = { '1m': 1, '2m': 2, '5m': 5, '15m': 15, '1D': 390 };
/** The usual distance between candles in pixels. */
const SPACING = 8;

/** The candles to show, so that the distance between them is as close as possible to the usual one. */
export function shownCandles(range: Range, calculated: Timeframe, width: number): Timeframe {
  if (width <= 0) return calculated;
  const { finer, minutes } = RANGES.find((r) => r.id === range)!;
  const stretch = (t: Timeframe) => Math.abs(Math.log((width * MINUTES[t]) / minutes / SPACING));
  const fitting = [calculated, ...finer.filter((t) => MINUTES[t] < MINUTES[calculated])];
  return fitting.reduce((best, t) => (stretch(t) < stretch(best) ? t : best));
}
