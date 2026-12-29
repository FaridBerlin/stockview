import { Channel, invoke } from '@tauri-apps/api/core';
import type {
  ChartData, FoundLevel, FoundTrendLine, MarketUpdate, Measure, MethodInfo, MethodResult, Quote, Range, Source, StockInfo, Timeframe,
} from './types';

/** The Rust engine's commands. They are defined in src-tauri/src/market.rs. */
export const engine = {
  start: () => invoke<Source>('start'),
  connectAlpaca: (keyId: string, secret: string) => invoke<Source>('connect_alpaca', { keyId, secret }),
  connectEurope: (key: string) => invoke<Source>('connect_europe', { key }),
  disconnectEurope: () => invoke<Source>('disconnect_europe'),
  disconnectAlpaca: () => invoke<Source>('disconnect_alpaca'),
  search: (query: string) => invoke<StockInfo[]>('search', { query }),
  describe: (symbols: string[]) => invoke<StockInfo[]>('describe', { symbols }),
  watch: (symbols: string[]) => invoke<void>('watch', { symbols }),
  quotes: (symbols: string[]) => invoke<Quote[]>('quotes', { symbols }),
  /**
   * Opens a chart in one of four slots, counted from 0. The window can show them in any order. `candles` are shown, and
   * everything is calculated from bars of `timeframe`.
   */
  openChart: (slot: number, symbol: string, timeframe: Timeframe, candles: Timeframe, range: Range) =>
    invoke<ChartData>('open_chart', { slot, symbol, timeframe, candles, range }),
  // The next four work on an open chart, and return nothing if another one took its slot.
  findLevels: (chart: number) => invoke<FoundLevel[] | null>('find_levels', { chart }),
  findTrendLines: (chart: number) => invoke<FoundTrendLine[] | null>('find_trend_lines', { chart }),
  applyMethod: (chart: number, method: string) =>
    invoke<MethodResult | null>('apply_method', { chart, method }),
  measure: (chart: number, from: number, to: number) =>
    invoke<Measure | null>('measure', { chart, from, to }),
  methods: () => invoke<MethodInfo[]>('methods'),
  /** Runs commands that other programs on this computer send to a development build. */
  serveCommands: (run: (request: unknown) => Promise<unknown>) => {
    const requests = new Channel<{ id: number; request: unknown }>();
    requests.onmessage = ({ id, request }) => {
      void run(request).then((answer) => invoke<void>('answer_command', { id, answer }));
    };
    return invoke<void>('serve_commands', { requests });
  },
  subscribe: (onUpdate: (update: MarketUpdate) => void) => {
    const updates = new Channel<MarketUpdate>();
    updates.onmessage = onUpdate;
    return invoke<void>('subscribe', { updates });
  },
};
