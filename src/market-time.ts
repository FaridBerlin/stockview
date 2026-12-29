export const NEW_YORK = 'America/New_York';

const formatter = (options: Intl.DateTimeFormatOptions) => {
  const zones = new Map<string, Intl.DateTimeFormat>();
  return (time: number, zone: string) => {
    let format = zones.get(zone);
    if (!format) zones.set(zone, format = new Intl.DateTimeFormat('en-GB', { timeZone: zone, ...options }));
    return format.format(time * 1000);
  };
};

export const formatTime = formatter({ hour: '2-digit', minute: '2-digit' });
export const formatDay = formatter({ day: 'numeric', month: 'short' });
export const formatMonth = formatter({ month: 'short' });
export const formatYear = formatter({ year: 'numeric' });
export const formatDate = formatter({ weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
export const formatDateTime = formatter({
  weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit',
});
const formatNumbers = formatter({
  hourCycle: 'h23', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit',
});

/** The city that a time zone is named after. */
export const cityOf = (zone: string): string => zone.split('/').at(-1)!.replace('_', ' ');

/** Local time as 2026-12-23 10:30, which `parseMarketTime` can read back. */
export function formatMarketTime(time: number, zone: string): string {
  const [day, month, year, hour, minute] = formatNumbers(time, zone).match(/\d+/g)!;
  return `${year}-${month}-${day} ${hour}:${minute}`;
}

/** Reads a day, or a day and time, in a time zone. A day alone is its first second. */
export function parseMarketTime(text: string, zone: string): { time: number; wholeDay: boolean } {
  const match = /^(\d{4}-\d{2}-\d{2})(?:[ T](\d{2}:\d{2})(?::\d{2})?)?$/.exec(text.trim());
  const wanted = `${match?.[1]} ${match?.[2] ?? '00:00'}`;
  const asUtc = Date.parse(`${wanted.replace(' ', 'T')}:00Z`) / 1000;
  if (match && Number.isFinite(asUtc)) {
    // From Helsinki in summer, three hours ahead of UTC, to New York in winter, five behind.
    for (let hours = -3; hours <= 5; hours++) {
      const time = asUtc + hours * 3600;
      if (formatMarketTime(time, zone) === wanted) return { time, wholeDay: match[2] === undefined };
    }
  }
  throw new Error(`"${text}" is not a time. Write 2026-12-23 or 2026-12-23 10:30, in ${cityOf(zone)} time.`);
}
