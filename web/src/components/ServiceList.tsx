import { secondsSince } from "../lib/format";
import { useText } from "../lib/i18n";
import type { HistoryHour, Monitor } from "../lib/types";
import { Icon } from "./Icon";
import { Link } from "./Link";
import { causeText, serviceStatus, StatusMark } from "./StatusMark";

function HistoryStrip({ history, label }: { history: HistoryHour[]; label: string }) {
  return <span className="strip" role="img" aria-label={label}>{history.map((hour, index) => <i key={index} className={`strip-${hour}`} />)}</span>;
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
  const hours = { up: 0, down: 0, unknown: 0, none: 0 };
  for (const hour of monitor.history ?? []) hours[hour] += 1;
  const history = monitor.history?.length ? t.history.summary(hours) : undefined;
  return <li className="service-card" title={history}>
    <div className="card-top">
      <StatusMark status={status} detail={status === "down" && monitor.down_since ? format.shortDuration(secondsSince(monitor.down_since)) : undefined} />
      <Icon name="next" />
    </div>
    <h3><Link className="card-button" to={{ name: "monitor", id: monitor.id }} onClick={() => onOpen(monitor.id)}>{monitor.name}</Link></h3>
    <p className="card-url">{monitor.url.replace(/^https?:\/\//, "").replace(/\/$/, "")}</p>
    {monitor.history && history && <HistoryStrip history={monitor.history} label={history} />}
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
