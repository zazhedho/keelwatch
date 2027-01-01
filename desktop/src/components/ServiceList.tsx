import { secondsSince } from "../lib/format";
import { useText } from "../lib/i18n";
import type { HistoryHour, Monitor } from "../lib/types";
import { Icon } from "./Icon";
import { causeText, serviceStatus, StatusMark } from "./StatusMark";

function HistoryStrip({ history }: { history: HistoryHour[] }) {
  const { t } = useText();
  const hours = { up: 0, down: 0, unknown: 0, none: 0 };
  for (const hour of history) hours[hour] += 1;
  const label = t.history.summary(hours);
  return <span className="strip" role="img" aria-label={label} title={label}>{history.map((hour, index) => <i key={index} className={`strip-${hour}`} />)}</span>;
}

// The name button covers its whole card, so a click anywhere opens the service.
function ServiceCard({ monitor, onOpen }: { monitor: Monitor; onOpen: (id: string) => void }) {
  const { t, format } = useText();
  const status = serviceStatus(monitor);
  const result = {
    down: monitor.down_error_kind && causeText(t, monitor.down_error_kind, monitor.down_status_code ?? null),
    up: t.list.answered(format.latency(monitor.last_latency_ms)),
    paused: t.list.paused,
    first: null,
    waiting: null,
    unknown: t.cause.uncertain,
  }[status];
  return <li className="service-card">
    <div className="card-top">
      <StatusMark status={status} detail={status === "down" && monitor.down_since ? format.shortDuration(secondsSince(monitor.down_since)) : undefined} />
      <Icon name="next" />
    </div>
    <h3><button className="card-button" type="button" onClick={() => onOpen(monitor.id)}>{monitor.name}</button></h3>
    <p className="card-url">{monitor.url.replace(/^https?:\/\//, "").replace(/\/$/, "")}</p>
    {!!monitor.history?.length && <HistoryStrip history={monitor.history} />}
    <div className="card-foot">
      {result && <span>{result}</span>}
      {monitor.uptime_24h !== null && <span>{t.list.uptime(format.uptime(monitor.uptime_24h))}</span>}
    </div>
  </li>;
}

export function ServiceCards({ monitors, onOpen }: { monitors: Monitor[]; onOpen: (id: string) => void }) {
  // Safari drops the list role from lists without bullets.
  return <ul className="service-cards" role="list">{monitors.map((monitor) => <ServiceCard key={monitor.id} monitor={monitor} onOpen={onOpen} />)}</ul>;
}
