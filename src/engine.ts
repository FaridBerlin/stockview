import { Channel, invoke } from '@tauri-apps/api/core';
import type {
  ChartData, FoundLevel, FoundTrendLine, MarketUpdate, MethodInfo, MethodResult, Quote, Source, StockInfo, Timeframe,
} from './types';

/** The Rust engine's commands. They are defined in src-tauri/src/market.rs. */
export const engine = {
  start: () => invoke<Source>('start'),
  connectAlpaca: (keyId: string, secret: string) => invoke<Source>('connect_alpaca', { keyId, secret }),
  disconnectAlpaca: () => invoke<Source>('disconnect_alpaca'),
  search: (query: string) => invoke<StockInfo[]>('search', { query }),
  describe: (symbols: string[]) => invoke<StockInfo[]>('describe', { symbols }),
  watch: (symbols: string[]) => invoke<void>('watch', { symbols }),
  quotes: (symbols: string[]) => invoke<Quote[]>('quotes', { symbols }),
  openChart: (symbol: string, timeframe: Timeframe) =>
    invoke<ChartData>('open_chart', { symbol, timeframe }),
  // The next three work on the open chart, and return nothing if `chart` is no longer that one.
  findLevels: (chart: number) => invoke<FoundLevel[] | null>('find_levels', { chart }),
  findTrendLines: (chart: number) => invoke<FoundTrendLine[] | null>('find_trend_lines', { chart }),
  applyMethod: (chart: number, method: string) =>
    invoke<MethodResult | null>('apply_method', { chart, method }),
  methods: () => invoke<MethodInfo[]>('methods'),
  subscribe: (onUpdate: (update: MarketUpdate) => void) => {
    const updates = new Channel<MarketUpdate>();
    updates.onmessage = onUpdate;
    return invoke<void>('subscribe', { updates });
  },
};
