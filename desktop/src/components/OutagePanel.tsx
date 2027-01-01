import { useText, type Text } from "../lib/i18n";
import { secondsSince, type createFormat } from "../lib/format";
import type { Monitor } from "../lib/types";
import { Icon } from "./Icon";
import { causeText } from "./StatusMark";

const shown = 3;

export function outageReason(t: Text, format: ReturnType<typeof createFormat>, monitor: Monitor): string {
  return [
    monitor.down_error_kind && `${causeText(t, monitor.down_error_kind, monitor.down_status_code ?? null)}.`,
    monitor.down_since && t.overview.since(format.moment(monitor.down_since)),
  ].filter(Boolean).join(" ");
}

export function OutagePanel({ monitors, onOpen }: { monitors: Monitor[]; onOpen: (id: string) => void }) {
  const { t, format } = useText();
  const oldestFirst = [...monitors].sort((a, b) => Date.parse(a.down_since ?? "") - Date.parse(b.down_since ?? ""));
  return <section className="panel panel--down" aria-label={t.overview.outages}>
    <ul>{oldestFirst.slice(0, shown).map((monitor) => <li key={monitor.id}>
      <Icon name="down" />
      <div>
        <strong>{t.overview.downFor(monitor.name, format.duration(secondsSince(monitor.down_since ?? "")))}</strong>
        <span>{outageReason(t, format, monitor)}</span>
      </div>
      <button className="button button--small" type="button" aria-label={t.overview.view(monitor.name)} onClick={() => onOpen(monitor.id)}>{t.overview.viewShort}</button>
    </li>)}</ul>
    {monitors.length > shown && <p>{t.overview.moreDown(monitors.length - shown)}</p>}
  </section>;
}
