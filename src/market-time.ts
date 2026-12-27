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
