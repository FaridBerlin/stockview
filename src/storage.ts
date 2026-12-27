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

export const storage = {
  watchlist: () => read<string[]>('watchlist', ['NRDV', 'HALO', 'KEST', 'BRUN', 'TILT']),
  saveWatchlist: (symbols: string[]) => write('watchlist', symbols),
  positions: () => read<Position[]>('positions', []),
  savePositions: (positions: Position[]) => write('positions', positions),
  drawings: (symbol: string) => read<Drawing[]>(`drawings:${symbol}`, []),
  saveDrawings: (symbol: string, drawings: Drawing[]) => write(`drawings:${symbol}`, drawings),
};
