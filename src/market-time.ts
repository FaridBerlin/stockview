const formatter = (options: Intl.DateTimeFormatOptions) => {
  const f = new Intl.DateTimeFormat('en-GB', { timeZone: 'America/New_York', ...options });
  return (time: number) => f.format(time * 1000);
};

export const formatTime = formatter({ hour: '2-digit', minute: '2-digit' });
export const formatDay = formatter({ day: 'numeric', month: 'short' });
export const formatMonth = formatter({ month: 'short' });
export const formatYear = formatter({ year: 'numeric' });
export const formatDate = formatter({ weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
export const formatDateTime = formatter({
  weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit',
});

const NEW_YORK = new Intl.DateTimeFormat('en-CA', {
  timeZone: 'America/New_York', hourCycle: 'h23',
  year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit',
});

/** New York time as 2026-12-23 10:30, which `parseMarketTime` can read back. */
export function formatMarketTime(time: number): string {
  const parts = Object.fromEntries(NEW_YORK.formatToParts(time * 1000).map((p) => [p.type, p.value]));
  return `${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}`;
}

/** Reads a day, or a day and time, in New York. A day alone is its first second. */
export function parseMarketTime(text: string): { time: number; wholeDay: boolean } {
  const match = /^(\d{4}-\d{2}-\d{2})(?:[ T](\d{2}:\d{2})(?::\d{2})?)?$/.exec(text.trim());
  const wanted = `${match?.[1]} ${match?.[2] ?? '00:00'}`;
  const asUtc = Date.parse(`${wanted.replace(' ', 'T')}:00Z`) / 1000;
  if (match && Number.isFinite(asUtc)) {
    // New York is four hours behind UTC in summer and five in winter.
    for (const hours of [4, 5]) {
      const time = asUtc + hours * 3600;
      if (formatMarketTime(time) === wanted) return { time, wholeDay: match[2] === undefined };
    }
  }
  throw new Error(`"${text}" is not a time. Write 2026-12-23 or 2026-12-23 10:30, in New York time.`);
}
