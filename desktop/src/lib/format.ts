import type { Text } from "./i18n/en";

export function createFormat(t: Text) {
  const percent = new Intl.NumberFormat(t.locale, { maximumFractionDigits: 2 });
  const time = new Intl.DateTimeFormat(t.locale, { hour: "2-digit", minute: "2-digit" });
  const full = new Intl.DateTimeFormat(t.locale, { dateStyle: "medium", timeStyle: "short" });
  const isToday = (value: number, now: number) => new Date(value).toDateString() === new Date(now).toDateString();

  const dateTime = (value: string) => {
    const date = new Date(value);
    return Number.isNaN(date.valueOf()) ? "–" : full.format(date);
  };
  return {
    dateTime,
    isToday,
    clock: (value: number) => time.format(value),
    moment: (value: string, now = Date.now()) => isToday(Date.parse(value), now) ? time.format(Date.parse(value)) : dateTime(value),
    latency: (value: number | null) => value === null ? "–" : `${value} ms`,
    uptime: (value: number | null) => {
      if (value === null || !Number.isFinite(value)) return t.noData;
      return `${percent.format(Math.min(100, Math.max(0, Math.floor(value * 100 + Number.EPSILON * 100) / 100)))}%`;
    },
    duration: (seconds: number) => {
      const minutes = Math.floor(Math.max(0, seconds) / 60);
      const hours = Math.floor(minutes / 60);
      const days = Math.floor(hours / 24);
      if (minutes === 0) return t.duration.less;
      if (days) return [t.duration.days(days), hours % 24 && t.duration.hours(hours % 24)].filter(Boolean).join(" ");
      if (hours) return [t.duration.hours(hours), minutes % 60 && t.duration.minutes(minutes % 60)].filter(Boolean).join(" ");
      return t.duration.minutes(minutes);
    },
    shortDuration: (seconds: number) => {
      const minutes = Math.floor(Math.max(0, seconds) / 60);
      const hours = Math.floor(minutes / 60);
      if (minutes === 0) return t.duration.shortLess;
      if (hours >= 24) return `${Math.floor(hours / 24)} ${t.duration.short.days}`;
      return hours ? `${hours} ${t.duration.short.hours}` : `${minutes} ${t.duration.short.minutes}`;
    },
    elapsed: (updatedAt: number, now = Date.now()) => {
      const seconds = Math.max(0, Math.floor((now - updatedAt) / 1000));
      if (seconds < 60) return t.duration.seconds(seconds);
      const minutes = Math.floor(seconds / 60);
      if (minutes < 60) return t.duration.minutes(minutes);
      const hours = Math.floor(minutes / 60);
      return hours < 24 ? t.duration.hours(hours) : t.duration.days(Math.floor(hours / 24));
    },
  };
}

export const secondsSince = (value: string) => (Date.now() - Date.parse(value)) / 1000;
