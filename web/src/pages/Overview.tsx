import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";

import { Notice } from "../components/Notice";
import { ServiceCards } from "../components/ServiceList";
import { outageReason, serviceStatus, sortMonitors, type ServiceStatus } from "../components/StatusMark";
import { secondsSince } from "../lib/format";
import { DataTimestamp } from "../components/DataTimestamp";
import { Icon } from "../components/Icon";
import { Link } from "../components/Link";
import { formError } from "../lib/api";
import { useText, type Text } from "../lib/i18n";
import { getAll, SessionGate } from "../lib/queries";
import type { Machine, Monitor } from "../lib/types";

type Counts = Record<ServiceStatus, number>;

function situation(t: Text, machines: number, monitors: Monitor[], count: Counts): { title: string; tone: "down" | "up" | "calm" } {
  if (!machines) return { title: t.overview.noServers, tone: "calm" };
  if (!monitors.length) return { title: t.overview.noServices, tone: "calm" };
  if (count.down) {
    const name = monitors.find((monitor) => serviceStatus(monitor) === "down")?.name ?? "";
    return { title: count.down === 1 ? t.overview.oneDown(name) : t.overview.down(count.down, monitors.length), tone: "down" };
  }
  if (count.unknown) return { title: t.overview.unknown(count.unknown), tone: "calm" };
  const active = monitors.length - count.paused;
  if (!active) return { title: t.overview.allPaused, tone: "calm" };
  if (count.up < active) return { title: t.overview.noneDown, tone: "calm" };
  return { title: count.paused ? t.overview.allActiveUp : t.overview.allUp, tone: "up" };
}

export function Overview({
  gate,
  onOpenMachine,
  onOpenMonitor,
  onAddMachine,
  onAddMonitor,
}: {
  gate: SessionGate;
  onOpenMachine: (id: string) => void;
  onOpenMonitor: (id: string) => void;
  onAddMachine: () => void;
  onAddMonitor: (machineId: string) => void;
}) {
  const { t, format } = useText();
  const machines = useQuery({ queryKey: ["machines"], queryFn: () => getAll<Machine>(gate, "/api/machines") });
  const monitors = useQuery({ queryKey: ["monitors"], queryFn: () => getAll<Monitor>(gate, "/api/monitors") });
  const focused = useRef(false);
  useEffect(() => {
    if (!focused.current && ((machines.data !== undefined && monitors.data !== undefined) || (machines.isError && !machines.data) || (monitors.isError && !monitors.data))) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
      focused.current = true;
    }
  }, [machines.data, machines.isError, monitors.data, monitors.isError]);
  const timestamps = [machines.dataUpdatedAt, monitors.dataUpdatedAt].filter((value) => value > 0);
  const latestData = timestamps.length ? Math.min(...timestamps) : 0;
  const staleError = machines.error ?? monitors.error;
  const refresh = () => { void machines.refetch(); void monitors.refetch(); };

  if ((machines.isError && !machines.data) || (monitors.isError && !monitors.data)) {
    const error = (machines.isError && !machines.data ? machines.error : monitors.error);
    return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.overview.title}</h1></div><Notice>{error && "kind" in error && error.kind === "offline" ? formError(t, error) : t.overview.failed}</Notice><button className="button" type="button" onClick={refresh}>{t.common.retry}</button></section>;
  }

  if (machines.isPending || monitors.isPending) return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.overview.title}</h1></div><p className="loading-line">{t.overview.loading}</p></section>;

  const dataMachines = machines.data ?? [];
  const dataMonitors = dataMachines.length ? monitors.data ?? [] : [];
  const isDown = (monitor: Monitor) => serviceStatus(monitor) === "down";
  const outages = dataMonitors.filter(isDown);
  const count: Counts = { down: 0, up: 0, paused: 0, first: 0, waiting: 0, unknown: 0 };
  for (const monitor of dataMonitors) count[serviceStatus(monitor)] += 1;
  const { title, tone } = situation(t, dataMachines.length, dataMonitors, count);
  const staleUp = !!staleError && tone === "up";
  const onlyOutage = outages.length === 1 ? outages[0] : undefined;
  const groups = dataMachines.map((machine) => {
    const rows = sortMonitors(dataMonitors.filter((monitor) => monitor.machine_id === machine.id));
    return { machine, rows, down: rows.filter(isDown).length };
  }).sort((a, b) => b.down - a.down || a.machine.name.localeCompare(b.machine.name, "id"));

  return (
    <section className="page" data-tone={staleUp ? "calm" : tone}>
      <div className={groups.length ? "band band--deep" : "band"}>
        <header className="page-heading">
          <div>
            <h1 tabIndex={-1}>{staleUp ? t.overview.title : title}</h1>
            {onlyOutage && <p>{[onlyOutage.down_since && t.overview.lasted(format.duration(secondsSince(onlyOutage.down_since))), outageReason(t, format, onlyOutage)].filter(Boolean).join(" ")}</p>}
            {dataMonitors.length > count.down && <p>{t.overview.counts(count.up, count.unknown, count.first + count.waiting, count.paused)}</p>}
            <div className="heading-meta">
              {!staleError && latestData > 0 && <DataTimestamp updatedAt={latestData} />}
              <button className="text-button" type="button" onClick={refresh}>{t.common.refresh}</button>
            </div>
          </div>
          <button className="button button--light button--icon" type="button" onClick={onAddMachine}><Icon name="plus" />{t.server.add}</button>
        </header>
        {staleError && latestData > 0 && <DataTimestamp updatedAt={latestData} error={staleError} />}
      </div>
      {groups.length === 0 && <p className="empty-inline">{t.overview.noServersHint}</p>}
      {groups.map(({ machine, rows }) => <section className="service-group" key={machine.id} aria-labelledby={`machine-${machine.id}`}>
        <div className="group-heading">
          <h2 id={`machine-${machine.id}`}><Link className="heading-button" to={{ name: "machine", id: machine.id }} onClick={() => onOpenMachine(machine.id)}>{machine.name}<Icon name="next" /></Link></h2>
          {machine.note && <p title={machine.note}>{machine.note}</p>}
          <button className="button button--soft button--icon" type="button" aria-label={t.service.addTo(machine.name)} onClick={() => onAddMonitor(machine.id)}><Icon name="plus" />{t.service.short}</button>
        </div>
        {rows.length ? <ServiceCards monitors={rows} onOpen={onOpenMonitor} /> : <p className="sheet empty-sheet">{t.overview.noServices}</p>}
      </section>)}
    </section>
  );
}
