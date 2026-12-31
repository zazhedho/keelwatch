export type ServiceStatus = "down" | "up" | "paused" | "waiting";

const statusText: Record<ServiceStatus, { mark: string; label: string }> = {
  down: { mark: "✕", label: "Mati" },
  up: { mark: "✓", label: "Hidup" },
  paused: { mark: "‖", label: "Jeda" },
  waiting: { mark: "○", label: "Menunggu cek pertama" },
};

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
