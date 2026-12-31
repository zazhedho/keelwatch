export function formatUptime(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "belum ada data";
  const percent = Math.min(100, Math.max(0, Math.floor(value * 100 + Number.EPSILON * 100) / 100));
  return `${new Intl.NumberFormat("id-ID", { maximumFractionDigits: 2 }).format(percent)}%`;
}

export function formatDuration(seconds: number): string {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  if (minutes === 0) return "kurang dari 1 menit";
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  if (days) return `${days} hari${hours % 24 ? ` ${hours % 24} jam` : ""}`;
  if (hours) return `${hours} jam${minutes % 60 ? ` ${minutes % 60} menit` : ""}`;
  return `${minutes} menit`;
}

export function formatClock(value: number): string {
  return new Intl.DateTimeFormat("id-ID", { hour: "2-digit", minute: "2-digit" }).format(value);
}

export function formatElapsed(updatedAt: number, now = Date.now()): string {
  const seconds = Math.max(0, Math.floor((now - updatedAt) / 1000));
  if (seconds < 60) return `${seconds} detik`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} menit`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} jam`;
  const days = Math.floor(hours / 24);
  return `${days} hari`;
}

export function formatDateTime(value: string): string {
  const date = new Date(value);
  return Number.isNaN(date.valueOf())
    ? "–"
    : new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "short" }).format(date);
}
