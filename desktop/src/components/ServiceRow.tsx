import { formatDuration, formatUptime } from "../lib/format";
import type { Monitor } from "../lib/types";
import { serviceStatus, StatusMark, statusLabel } from "./StatusMark";

export function ServiceRow({ monitor, onOpen }: { monitor: Monitor; onOpen: () => void }) {
  const status = serviceStatus(monitor.paused, monitor.state, monitor.last_checked_at);
  const duration = monitor.down_since ? formatDuration((Date.now() - Date.parse(monitor.down_since)) / 1000) : "–";
  return (
    <article className="service-row" aria-label={`Layanan ${monitor.name}: ${statusLabel(status)}`}>
      <StatusMark status={status} />
      <button className="service-name" type="button" onClick={onOpen}>{monitor.name}</button>
      <span className="service-duration" aria-label={`Mati sejak: ${status === "down" ? duration : "–"}`}>{status === "down" ? duration : "–"}</span>
      <span className="service-latency" aria-label={`Waktu jawab: ${monitor.last_latency_ms === null ? "–" : `${monitor.last_latency_ms} ms`}`}>{monitor.last_latency_ms === null ? "–" : `${monitor.last_latency_ms} ms`}</span>
      <span className="service-uptime" aria-label={`Hidup 24 jam: ${formatUptime(monitor.uptime_24h)}`}>{formatUptime(monitor.uptime_24h)}</span>
    </article>
  );
}
