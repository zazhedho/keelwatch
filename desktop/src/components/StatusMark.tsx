import type { Monitor } from "../lib/types";

export type ServiceStatus = "down" | "up" | "paused" | "first" | "waiting" | "unknown";

const statusText: Record<ServiceStatus, { mark: string; label: string }> = {
  down: { mark: "✕", label: "Mati" },
  up: { mark: "✓", label: "Hidup" },
  paused: { mark: "‖", label: "Jeda" },
  first: { mark: "○", label: "Menunggu cek pertama" },
  waiting: { mark: "○", label: "Menunggu hasil cek" },
  unknown: { mark: "?", label: "Tidak pasti" },
};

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

export function StatusMark({ status }: { status: ServiceStatus }) {
  const item = statusText[status];
  return <span className={`status status--${status}`}><span aria-hidden="true">{item.mark}</span> {item.label}</span>;
}

export function sortMonitors(monitors: Monitor[]): Monitor[] {
  return [...monitors].sort((a, b) => {
    const status = serviceStatus(a);
    const nextStatus = serviceStatus(b);
    return order[status] - order[nextStatus] || a.name.localeCompare(b.name, "id");
  });
}
