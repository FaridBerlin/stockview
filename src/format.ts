export const money = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });
export const price = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
export const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

export const signed = (n: number, digits = 2) => {
  const size = Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits });
  return `${n < 0 ? '−' : '+'}${size}`;
};

export const direction = (n: number) => (n < 0 ? 'down' : 'up');

export const describe = (error: unknown) => (error instanceof Error ? error.message : String(error));
