import { Channel, invoke } from '@tauri-apps/api/core';
import type { ChartData, MarketUpdate, Quote, StockInfo, Timeframe } from './types';

/** The Rust engine's commands. They are defined in src-tauri/src/market.rs. */
export const engine = {
  feedLabel: () => invoke<string>('feed_label'),
  search: (query: string) => invoke<StockInfo[]>('search', { query }),
  quotes: (symbols: string[]) => invoke<Quote[]>('quotes', { symbols }),
  openChart: (symbol: string, timeframe: Timeframe) =>
    invoke<ChartData>('open_chart', { symbol, timeframe }),
  subscribe: (onUpdate: (update: MarketUpdate) => void) => {
    const updates = new Channel<MarketUpdate>();
    updates.onmessage = onUpdate;
    return invoke<void>('subscribe', { updates });
  },
};
