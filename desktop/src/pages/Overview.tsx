import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";

import { Notice } from "../components/Notice";
import { ServiceRows, ServiceTable } from "../components/ServiceList";
import { serviceStatus, sortMonitors } from "../components/StatusMark";
import { DataTimestamp } from "../components/DataTimestamp";
import { Icon } from "../components/Icon";
import { OutagePanel } from "../components/OutagePanel";
import { formError } from "../lib/api";
import { useText, type Text } from "../lib/i18n";
import { getAll, SessionGate } from "../lib/queries";
import type { Machine, Monitor } from "../lib/types";

function headline(t: Text, machines: number, monitors: Monitor[]): string {
  if (!machines) return t.overview.noServers;
  if (!monitors.length) return t.overview.noServices;
  const count = (status: string) => monitors.filter((monitor) => serviceStatus(monitor) === status).length;
  const active = monitors.length - count("paused");
  if (count("down")) return t.overview.down(count("down"), monitors.length);
  if (count("unknown")) return t.overview.unknown(count("unknown"));
  if (!active) return t.overview.allPaused;
  if (count("up") < active) return t.overview.noneDown;
  return active < monitors.length ? t.overview.allActiveUp : t.overview.allUp;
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
  const { t } = useText();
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
    return <section className="page error-page"><h1 tabIndex={-1}>{t.overview.title}</h1><Notice>{error && "kind" in error && error.kind === "offline" ? formError(t, error) : t.overview.failed}</Notice><button className="button" type="button" onClick={refresh}>{t.common.retry}</button></section>;
  }

  if (machines.isPending || monitors.isPending) return <section className="page"><h1 tabIndex={-1}>{t.overview.title}</h1><p className="loading-line">{t.overview.loading}</p></section>;

  const dataMachines = machines.data ?? [];
  const dataMonitors = monitors.data ?? [];
  const isDown = (monitor: Monitor) => serviceStatus(monitor) === "down";
  const outages = dataMonitors.filter(isDown);
  const unknownCount = dataMonitors.filter((monitor) => serviceStatus(monitor) === "unknown").length;
  const groups = dataMachines.map((machine) => {
    const rows = sortMonitors(dataMonitors.filter((monitor) => monitor.machine_id === machine.id));
    return { machine, rows, down: rows.filter(isDown).length };
  }).sort((a, b) => b.down - a.down || a.machine.name.localeCompare(b.machine.name, "id"));

  return (
    <section className="page overview-page">
      <header className="page-heading">
        <div>
          <h1 tabIndex={-1}>{headline(t, dataMachines.length, dataMonitors)}</h1>
          <div className="heading-meta">
            {outages.length > 0 && unknownCount > 0 && <span>{t.overview.unknown(unknownCount)}</span>}
            {!staleError && latestData > 0 && <DataTimestamp updatedAt={latestData} />}
            <button className="text-button" type="button" onClick={refresh}>{t.common.refresh}</button>
          </div>
        </div>
        <button className="button button--icon" type="button" aria-label={t.server.add} onClick={onAddMachine}><Icon name="plus" />{t.server.short}</button>
      </header>
      {staleError && latestData > 0 && <DataTimestamp updatedAt={latestData} error={staleError} />}
      {outages.length > 0 && <OutagePanel monitors={outages} onOpen={onOpenMonitor} />}
      {dataMachines.length === 0 ? <p className="empty-inline">{t.overview.noServersHint}</p> : <ServiceTable>
        {groups.map(({ machine, rows }) => <div className="machine-group" role="rowgroup" key={machine.id} aria-labelledby={`machine-${machine.id}`}>
          <div role="row"><div className="machine-group-heading" role="cell" aria-colspan={5}>
            <div>
              <h2 id={`machine-${machine.id}`}><button className="heading-button" type="button" onClick={() => onOpenMachine(machine.id)}>{machine.name}</button></h2>
              {machine.note && <p>{machine.note}</p>}
            </div>
            <button className="text-button text-button--icon" type="button" aria-label={t.service.addTo(machine.name)} onClick={() => onAddMonitor(machine.id)}><Icon name="plus" />{t.service.short}</button>
          </div></div>
          {rows.length ? <ServiceRows monitors={rows} onOpen={onOpenMonitor} /> : <div role="row"><p className="empty-services" role="cell" aria-colspan={5}>{t.overview.noServices}</p></div>}
        </div>)}
      </ServiceTable>}
    </section>
  );
}
