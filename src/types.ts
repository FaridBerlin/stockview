/** One candle. `time` is the bar's opening time in Unix seconds (UTC). */
export interface Bar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

export const TIMEFRAMES = ['5m', '15m', '1h', '1D', '1W'] as const;
export type Timeframe = (typeof TIMEFRAMES)[number];

export const isIntraday = (tf: Timeframe): boolean => tf !== '1D' && tf !== '1W';

export interface StockInfo {
  symbol: string;
  name: string;
}

export interface Quote {
  symbol: string;
  price: number;
  previousClose: number;
}

/** Where prices come from. */
export interface Source {
  id: string;
  label: string;
  description: string;
  starterSymbols: string[];
  warning: string | null;
}

export type OverlayId = 'sma20' | 'sma50' | 'vwap';

export interface LinePoint {
  time: number;
  value: number;
}

export interface ChartData extends Record<OverlayId, LinePoint[]> {
  /** Identifies this opening of the chart, to match it with live updates. */
  id: number;
  bars: Bar[];
}

/** The newest bar and its indicator values after a price change. */
export interface ChartTail extends Record<OverlayId, number | null> {
  id: number;
  bar: Bar;
}

export interface MarketUpdate {
  quotes: Quote[];
  chart: ChartTail | null;
  /** Why live prices are not arriving, or null if all is well. */
  problem: string | null;
}

/** A point on the chart, stored as time and price so it survives zooming and timeframe changes. */
export interface Point {
  time: number;
  price: number;
}

export const DRAWING_COLORS = ['green', 'red', 'black'] as const;
export type DrawingColor = (typeof DRAWING_COLORS)[number];

export type Drawing = {
  id: string;
  /** Missing on drawings saved before colors could be chosen. They are shown in black. */
  color?: DrawingColor;
} & (
  | { kind: 'trend'; a: Point; b: Point }
  | { kind: 'rect'; a: Point; b: Point }
  | { kind: 'text'; at: Point; text: string }
  | {
      kind: 'level';
      price: number;
      /** Shown above the line. */
      note?: string;
      /** Found by the app. Replaced the next time levels are searched, unless the user moves it. */
      found?: boolean;
    }
);

/** A price where the stock has turned around before. */
export interface FoundLevel {
  kind: 'support' | 'resistance';
  price: number;
  touches: number;
}

export interface Position {
  id: string;
  symbol: string;
  shares: number;
  buyPrice: number;
}
