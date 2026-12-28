import type { Drawing, OverlayId, Position, Range } from './types';

const PREFIX = 'stock-view:';

function read<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(PREFIX + key);
    return raw === null ? fallback : (JSON.parse(raw) as T);
  } catch {
    return fallback;
  }
}

function write(key: string, value: unknown): void {
  localStorage.setItem(PREFIX + key, JSON.stringify(value));
}

/** What the window shows, so that it looks the same after a restart. */
export interface Layout {
  count: 1 | 4;
  /** The chart in use, counted from 0. */
  active: number;
  /** Whether all charts share one period and method. */
  alike: boolean;
  charts: { symbol: string; range: Range; method: string | null }[];
  overlays: Record<OverlayId, { alone: boolean; withMethod: boolean }>;
  /** Method lines that are switched off. */
  hidden: string[];
}

/** Everything the user saves, kept apart for each price source. */
export const savedFor = (source: string) => ({
  watchlist: () => read<string[] | null>(`${source}:watchlist`, null),
  saveWatchlist: (symbols: string[]) => write(`${source}:watchlist`, symbols),
  positions: () => read<Position[]>(`${source}:positions`, []),
  savePositions: (positions: Position[]) => write(`${source}:positions`, positions),
  layout: () => read<Partial<Layout>>(`${source}:layout`, {}),
  saveLayout: (layout: Layout) => write(`${source}:layout`, layout),
  drawings: (symbol: string) => read<Drawing[]>(`${source}:drawings:${symbol}`, []),
  saveDrawings: (symbol: string, drawings: Drawing[]) => write(`${source}:drawings:${symbol}`, drawings),
});
