import type { MethodInfo, Range, Timeframe } from './types';

/** What each button above the chart shows, and with which candles. */
export const RANGES: { id: Range; label: string; candles: Timeframe }[] = [
  { id: '1h', label: 'Last hour', candles: '1m' },
  { id: '4h', label: 'Last 4 hours', candles: '5m' },
  { id: '8h', label: 'Last 8 hours', candles: '5m' },
  { id: '1D', label: 'Last trading day', candles: '5m' },
  { id: '1W', label: 'Last week', candles: '15m' },
  { id: '6M', label: 'Last 6 months', candles: '1D' },
];

export const CANDLE_NAMES: Record<Timeframe, string> = {
  '1m': '1-minute candles',
  '5m': '5-minute candles',
  '15m': '15-minute candles',
  '1D': 'Daily candles',
};

/** The candles for a range. A trading method that needs others gets them, if they still fit the range. */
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
