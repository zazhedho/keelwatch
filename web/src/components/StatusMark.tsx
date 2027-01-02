import type { createFormat } from "../lib/format";
import { useText, type Text } from "../lib/i18n";
import type { Monitor } from "../lib/types";

export type ServiceStatus = "down" | "up" | "paused" | "first" | "waiting" | "unknown";

const order: Record<ServiceStatus, number> = { down: 0, unknown: 1, first: 2, waiting: 2, up: 3, paused: 4 };
const maxCheckAge = 5 * 60_000;

export function serviceStatus(monitor: Monitor): ServiceStatus {
  if (monitor.paused) return "paused";
  if (monitor.state === "down") return "down";
  if (!monitor.last_checked_at) return "first";
  if (monitor.state === "pending") return "waiting";
  const age = Date.parse(monitor.observed_at ?? "") - Date.parse(monitor.last_checked_at);
  return monitor.last_latency_ms !== null && age >= 0 && age <= maxCheckAge ? "up" : "unknown";
}

export function StatusMark({ status, detail }: { status: ServiceStatus; detail?: string }) {
  const { t } = useText();
  return <span className={`status status--${status}`}><b>{t.status[status]}</b>{detail && <span>{detail}</span>}</span>;
}

// The color of the page header: "calm" when nothing certain can be said.
export const statusTone = (status: ServiceStatus) => status === "down" || status === "up" ? status : "calm";

export function causeText(t: Text, kind: string, code: number | null): string {
  if (kind === "status") return t.cause.status(code);
  return kind === "dns" || kind === "connect" || kind === "tls" || kind === "timeout" || kind === "blocked_address" ? t.cause[kind] : t.cause.other;
}

export function outageReason(t: Text, format: ReturnType<typeof createFormat>, monitor: Monitor): string {
  return [
    monitor.down_error_kind && `${causeText(t, monitor.down_error_kind, monitor.down_status_code ?? null)}.`,
    monitor.down_since && t.overview.since(format.moment(monitor.down_since)),
  ].filter(Boolean).join(" ");
}

export function sortMonitors(monitors: Monitor[]): Monitor[] {
  return [...monitors].sort((a, b) => order[serviceStatus(a)] - order[serviceStatus(b)] || a.name.localeCompare(b.name, "id"));
}
