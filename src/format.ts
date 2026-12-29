/** A number with a fixed count of decimals. */
export const fixed = (value: number, decimals = 2) => {
  // Charts write many numbers for every picture, and making a format is slow.
  const format = fixedFormats[decimals] ??= new Intl.NumberFormat('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
  return format.format(value);
};
const fixedFormats: Intl.NumberFormat[] = [];
export const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

const moneyFormats = new Map<string, Intl.NumberFormat>();

function formatMoney(value: number, currency: string, decimals = 2): string {
  const key = `${currency} ${decimals}`;
  let format = moneyFormats.get(key);
  if (!format) {
    moneyFormats.set(key, format = new Intl.NumberFormat('en-US', {
      style: 'currency', currency, minimumFractionDigits: decimals, maximumFractionDigits: decimals,
    }));
  }
  return format.format(value);
}

/** London quotes most prices in pence, but amounts of money are easier to read in pounds. */
const PENCE = 'GBX';
export const wholeCurrency = (currency: string) => (currency === PENCE ? 'GBP' : currency);
export const inWholeCurrency = (value: number, currency: string) => (currency === PENCE ? value / 100 : value);

/** A price as the exchange quotes it. US prices, the usual case here, go without a sign. */
export const quoted = (value: number, currency: string, decimals = 2) => {
  if (currency === 'USD') return fixed(value, decimals);
  return currency === PENCE ? `${fixed(value, decimals)}p` : formatMoney(value, currency, decimals);
};

/** An amount of money, given in the unit that prices are quoted in. */
export const money = (value: number, currency: string) => formatMoney(inWholeCurrency(value, currency), wholeCurrency(currency));

export const signed = (n: number, digits = 2) => `${n < 0 ? '−' : '+'}${fixed(Math.abs(n), digits)}`;

export const direction = (n: number) => (n < 0 ? 'down' : 'up');

export const describe = (error: unknown) => (error instanceof Error ? error.message : String(error));
