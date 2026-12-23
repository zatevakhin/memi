/** Times in the reader's zone and language. One clock, so that all of a page's times agree. */
class Clock {
  now = $state(Date.now());
  start() {
    const timer = setInterval(() => { this.now = Date.now(); }, 30_000);
    return () => clearInterval(timer);
  }
}
export const clock = new Clock();

const exactly = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium' });
const short = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
const minutes = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'long' });
const thisYear = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' });
const otherYear = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

export const exact = (at: string) => exactly.format(new Date(at));
export const dayAndTime = (at: string) => short.format(new Date(at));
export const clockTime = (at: string) => minutes.format(new Date(at));

/** How long something has lasted: `3 h 20 min`. */
export function lasting(ms: number) {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return 'less than a minute';
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h${minutes % 60 ? ` ${minutes % 60} min` : ''}`;
  const days = Math.floor(hours / 24);
  return `${days} ${days === 1 ? 'day' : 'days'}${hours % 24 ? ` ${hours % 24} h` : ''}`;
}

/** `Today`, `Yesterday` or the date. */
export function dayName(at: string, now: number) {
  const [day, today] = [new Date(at), new Date(now)].map((time) => new Date(time.getFullYear(), time.getMonth(), time.getDate()));
  const ago = Math.round((today.getTime() - day.getTime()) / 86_400_000);
  if (ago === 0 || ago === 1) return ago ? 'Yesterday' : 'Today';
  return (day.getFullYear() === today.getFullYear() ? weekday : otherYear).format(day);
}

export function ago(at: string, now: number) {
  const time = new Date(at);
  const seconds = (now - time.getTime()) / 1000;
  if (seconds >= -60 && seconds < 60) return 'now';
  if (seconds > 0 && seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds > 0 && seconds < 24 * 3600) return `${Math.floor(seconds / 3600)} h ago`;
  return (time.getFullYear() === new Date(now).getFullYear() ? thisYear : otherYear).format(time);
}
