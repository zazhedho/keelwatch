import { formatDuration, formatUptime } from "../lib/format";
import type { Monitor } from "../lib/types";
import { serviceStatus, StatusMark } from "./StatusMark";

export function ServiceList({ monitors, onOpen }: { monitors: Monitor[]; onOpen: (id: string) => void }) {
  return (
    <div className="service-list">
      <table>
        <thead><tr><th scope="col">Status</th><th scope="col">Layanan</th><th scope="col">Lama mati</th><th scope="col">Waktu jawab</th><th scope="col">Hidup 24 jam</th></tr></thead>
        <tbody>{monitors.map((monitor) => {
          const status = serviceStatus(monitor.paused, monitor.state, monitor.last_checked_at);
          return <tr key={monitor.id}>
            <td><StatusMark status={status} /></td>
            <td><button className="service-name" type="button" onClick={() => onOpen(monitor.id)}>{monitor.name}</button></td>
            <td>{status === "down" && monitor.down_since ? formatDuration((Date.now() - Date.parse(monitor.down_since)) / 1000) : "–"}</td>
            <td>{monitor.last_latency_ms === null ? "–" : `${monitor.last_latency_ms} ms`}</td>
            <td>{formatUptime(monitor.uptime_24h)}</td>
          </tr>;
        })}</tbody>
      </table>
    </div>
  );
}
