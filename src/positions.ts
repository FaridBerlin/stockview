import type { Position } from './types';

export interface Result {
  value: number;
  cost: number;
  profit: number;
  percent: number;
}

const result = (value: number, cost: number): Result => ({
  value, cost, profit: value - cost, percent: cost ? ((value - cost) / cost) * 100 : 0,
});

export const positionResult = (p: Position, price: number): Result =>
  result(p.shares * price, p.shares * p.buyPrice);

/** Adds up positions, skipping any whose price is not known. */
export function totalResult(positions: Position[], prices: ReadonlyMap<string, number>): Result {
  let value = 0;
  let cost = 0;
  for (const p of positions) {
    const price = prices.get(p.symbol);
    if (price === undefined) continue;
    value += p.shares * price;
    cost += p.shares * p.buyPrice;
  }
  return result(value, cost);
}
