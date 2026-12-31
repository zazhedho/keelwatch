import type { Monitor } from "../lib/types";

export type ServiceStatus = "down" | "up" | "paused" | "waiting" | "unknown";

const statusText: Record<ServiceStatus, { mark: string; label: string }> = {
  down: { mark: "✕", label: "Mati" },
  up: { mark: "✓", label: "Hidup" },
  paused: { mark: "‖", label: "Jeda" },
  waiting: { mark: "○", label: "Menunggu cek pertama" },
  unknown: { mark: "?", label: "Tidak pasti" },
};

const order: Record<ServiceStatus, number> = { down: 0, waiting: 1, up: 2, paused: 3, unknown: 4 };

export function serviceStatus(paused: boolean, state: string, lastCheckedAt: string | null): ServiceStatus {
  if (paused) return "paused";
  if (!lastCheckedAt || state === "pending") return "waiting";
  return state === "down" ? "down" : "up";
}

export function StatusMark({ status }: { status: ServiceStatus }) {
  const item = statusText[status];
  return <span className={`status status--${status}`}><span aria-hidden="true">{item.mark}</span> {item.label}</span>;
}

export function statusLabel(status: ServiceStatus) {
  return statusText[status].label;
}

export function sortMonitors(monitors: Monitor[]): Monitor[] {
  return [...monitors].sort((a, b) => {
    const status = serviceStatus(a.paused, a.state, a.last_checked_at);
    const nextStatus = serviceStatus(b.paused, b.state, b.last_checked_at);
    return order[status] - order[nextStatus] || a.name.localeCompare(b.name, "id");
  });
}
