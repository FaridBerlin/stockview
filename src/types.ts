/** One candle. `time` is the bar's opening time in Unix seconds (UTC). */
export interface Bar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

/** How much time one candle covers. The app chooses it to suit the range. */
export type Timeframe = '1m' | '2m' | '5m' | '15m' | '1D';

/** How much time the chart shows at first. */
export type Range = '1h' | '4h' | '8h' | '1D' | '1W' | '6M';

export const isIntraday = (tf: Timeframe): boolean => tf !== '1D';

export interface StockInfo {
  symbol: string;
  name: string;
  /** Empty for US stocks, whose exchange does not matter here. */
  exchange: string;
  /** An ISO code, or GBX for pence. */
  currency: string;
}

export interface Quote {
  symbol: string;
  price: number;
  previousClose: number;
  /** How many decimals the stock's prices need. */
  decimals: number;
}

/** Where prices come from. */
export interface Source {
  id: string;
  label: string;
  description: string;
  starterSymbols: string[];
  /** Whether European stocks are available too. */
  europe: boolean;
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
  /** The time zone of the exchange, such as Europe/Berlin. */
  zone: string;
  /** How many decimals the prices need. */
  decimals: number;
  /** Where the range that was asked for starts. */
  shown_from: number | null;
  bars: Bar[];
  /** Shorter candles to show in place of the bars. Lines and methods still belong to the bars. */
  finer: { timeframe: Timeframe; bars: Bar[] } | null;
}

/** The newest bar and its indicator values after a price change. */
export interface ChartTail extends Record<OverlayId, number | null> {
  /** Where the chart was opened, from 0 to 3. */
  slot: number;
  id: number;
  bar: Bar;
  /** The newest of the finer candles, if there are any. */
  finer: Bar | null;
}

export interface MarketUpdate {
  quotes: Quote[];
  charts: ChartTail[];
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
  | { kind: 'trend'; a: Point; b: Point; found?: boolean }
  | { kind: 'rect'; a: Point; b: Point }
  | { kind: 'text'; at: Point; text: string }
  | {
      kind: 'level';
      price: number;
      /** Shown above the line. */
      note?: string;
      /** Found by the app, like trend lines with this mark. Replaced by the next search, unless the user moves it. */
      found?: boolean;
    }
);

/** A price where the stock has turned around before. */
export interface FoundLevel {
  kind: 'support' | 'resistance';
  price: number;
  touches: number;
}

/** A sloped line along the lows or highs, up to the newest bar. */
export interface FoundTrendLine {
  kind: 'support' | 'resistance';
  startTime: number;
  startPrice: number;
  endTime: number;
  endPrice: number;
  touches: number;
}

/** What the price did over a period. */
export interface Measure {
  firstTime: number;
  lastTime: number;
  bars: number;
  open: number;
  close: number;
  change: number;
  changePercent: number;
  high: number;
  highTime: number;
  low: number;
  lowTime: number;
  rangePercent: number;
  averageVolume: number;
}

/** A trading method. The rules are in crates/engine/src/methods. */
export interface MethodInfo {
  id: string;
  name: string;
  style: 'day' | 'swing' | 'both';
  usesVolume: boolean;
  timeframes: Timeframe[];
  idea: string;
  entry: string;
  exit: string;
  /** What has to happen for the next entry. */
  waitingFor: string;
  /** The exit rule in a few words, for methods without a target. */
  leave: string | null;
}

export interface MethodLine {
  name: string;
  look: 'fast' | 'slow' | 'edge' | 'average20' | 'average50' | 'vwap' | 'end' | 'stop' | 'guide' | 'cloud';
  /** The values are not prices, so the line gets its own place below the chart. */
  own_scale: boolean;
  pieces: LinePoint[][];
}

/** A moment when a method's entry rule was met, and what happened then. */
export interface Setup {
  time: number;
  side: 'buy' | 'short';
  entry: number;
  stop: number;
  /** Null if the method leaves by its own rule instead. */
  target: number | null;
  /** What the entry was based on, in a few words. */
  reason: string;
  outcome: 'open' | 'target' | 'stop' | 'rule' | 'dayEnd';
  until: number;
  /** The price at which it was closed, or the last close while it is open. */
  exit: number;
  /** While open: the price beyond which the exit rule closes it, if that is a price. */
  leaveAt: number | null;
  /** Profit or loss as a multiple of the risk. */
  result: number;
}

export interface MethodResult {
  lines: MethodLine[];
  /** If not empty, only one piece of each line is shown at a time, and these are the times from which each applies. */
  parts: number[];
  setups: Setup[];
  summary: { closed: number; won: number; average: number };
  since: number | null;
}

export interface Position {
  id: string;
  symbol: string;
  shares: number;
  buyPrice: number;
}
