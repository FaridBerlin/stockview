import type { Drawing, Position } from './types';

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

/** Everything the user saves, kept apart for each price source. */
export const savedFor = (source: string) => ({
  watchlist: () => read<string[] | null>(`${source}:watchlist`, null),
  saveWatchlist: (symbols: string[]) => write(`${source}:watchlist`, symbols),
  positions: () => read<Position[]>(`${source}:positions`, []),
  savePositions: (positions: Position[]) => write(`${source}:positions`, positions),
  drawings: (symbol: string) => read<Drawing[]>(`${source}:drawings:${symbol}`, []),
  saveDrawings: (symbol: string, drawings: Drawing[]) => write(`${source}:drawings:${symbol}`, drawings),
});
