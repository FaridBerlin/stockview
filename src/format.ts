export const price = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
export const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

const moneyFormats = new Map<string, Intl.NumberFormat>();

function formatMoney(value: number, currency: string): string {
  let format = moneyFormats.get(currency);
  if (!format) moneyFormats.set(currency, format = new Intl.NumberFormat('en-US', { style: 'currency', currency }));
  return format.format(value);
}

/** London quotes most prices in pence, but amounts of money are easier to read in pounds. */
const PENCE = 'GBX';
export const wholeCurrency = (currency: string) => (currency === PENCE ? 'GBP' : currency);
export const inWholeCurrency = (value: number, currency: string) => (currency === PENCE ? value / 100 : value);

/** A price as the exchange quotes it. US prices, the usual case here, go without a sign. */
export const quoted = (value: number, currency: string) => {
  if (currency === 'USD') return price.format(value);
  return currency === PENCE ? `${price.format(value)}p` : formatMoney(value, currency);
};

/** An amount of money, given in the unit that prices are quoted in. */
export const money = (value: number, currency: string) => formatMoney(inWholeCurrency(value, currency), wholeCurrency(currency));

export const signed = (n: number, digits = 2) => {
  const size = Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits });
  return `${n < 0 ? '−' : '+'}${size}`;
};

export const direction = (n: number) => (n < 0 ? 'down' : 'up');

export const describe = (error: unknown) => (error instanceof Error ? error.message : String(error));
