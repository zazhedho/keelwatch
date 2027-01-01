import type { ReactNode } from "react";

import { secondsSince } from "../lib/format";
import { useText } from "../lib/i18n";
import type { HistoryHour, Monitor } from "../lib/types";
import { serviceStatus, StatusMark } from "./StatusMark";

function HistoryStrip({ history }: { history: HistoryHour[] }) {
  const { t } = useText();
  const hours = { up: 0, down: 0, unknown: 0, none: 0 };
  for (const hour of history) hours[hour] += 1;
  const label = t.history.summary(hours);
  return <span className="strip" role="img" aria-label={label} title={label}>{history.map((hour, index) => <i key={index} className={`strip-${hour}`} />)}</span>;
}

// Roles are explicit because the phone layout turns the rows into grids.
export function ServiceTable({ children }: { children: ReactNode }) {
  const { t } = useText();
  return <div className="service-table" role="table" aria-label={t.list.label}>
    <div role="rowgroup"><div className="service-row service-head" role="row">
      {[t.list.status, t.list.service, t.list.history, t.list.latency, t.list.uptime].map((name) => <span key={name} role="columnheader">{name}</span>)}
    </div></div>
    {children}
  </div>;
}

export function ServiceRows({ monitors, onOpen }: { monitors: Monitor[]; onOpen: (id: string) => void }) {
  const { format } = useText();
  return <>{monitors.map((monitor) => {
    const status = serviceStatus(monitor);
    return <div className="service-row" role="row" key={monitor.id}>
      <span role="cell"><StatusMark status={status} />{status === "down" && monitor.down_since && <small>{format.shortDuration(secondsSince(monitor.down_since))}</small>}</span>
      <span role="cell"><button className="service-name" type="button" onClick={() => onOpen(monitor.id)}>{monitor.name}</button><small>{monitor.url.replace(/^https?:\/\//, "").replace(/\/$/, "")}</small></span>
      <span role="cell">{monitor.history?.length ? <HistoryStrip history={monitor.history} /> : "–"}</span>
      <span role="cell">{format.latency(monitor.last_latency_ms)}</span>
      <span role="cell">{format.uptime(monitor.uptime_24h)}</span>
    </div>;
  })}</>;
}
