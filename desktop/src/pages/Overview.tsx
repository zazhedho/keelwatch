import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";

import { Notice } from "../components/Notice";
import { ServiceList } from "../components/ServiceList";
import { serviceStatus, sortMonitors } from "../components/StatusMark";
import { DataTimestamp } from "../components/DataTimestamp";
import { getAll, SessionGate } from "../lib/queries";
import type { Machine, Monitor } from "../lib/types";

export function Overview({
  gate,
  onOpenMachine,
  onOpenMonitor,
  onAddMonitor,
}: {
  gate: SessionGate;
  onOpenMachine: (id: string) => void;
  onOpenMonitor: (id: string) => void;
  onAddMonitor: (machineId: string) => void;
}) {
  const machines = useQuery({ queryKey: ["machines"], queryFn: () => getAll<Machine>(gate, "/api/machines") });
  const monitors = useQuery({ queryKey: ["monitors"], queryFn: () => getAll<Monitor>(gate, "/api/monitors") });
  const focused = useRef(false);
  useEffect(() => {
    if (!focused.current && ((machines.data !== undefined && monitors.data !== undefined) || (machines.isError && !machines.data) || (monitors.isError && !monitors.data))) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
      focused.current = true;
    }
  }, [machines.data, machines.isError, monitors.data, monitors.isError]);
  const downCount = monitors.data?.filter((monitor) => serviceStatus(monitor) === "down").length ?? 0;
  const unknownCount = monitors.data?.filter((monitor) => serviceStatus(monitor) === "unknown").length ?? 0;
  const timestamps = [machines.dataUpdatedAt, monitors.dataUpdatedAt].filter((value) => value > 0);
  const latestData = timestamps.length ? Math.min(...timestamps) : 0;
  const staleError = machines.error ?? monitors.error;

  if ((machines.isError && !machines.data) || (monitors.isError && !monitors.data)) {
    const error = (machines.isError && !machines.data ? machines.error : monitors.error);
    return <section className="page error-page"><h1 tabIndex={-1}>Ringkasan</h1><Notice>{error && "kind" in error && error.kind === "offline" ? "Server tidak bisa dihubungi" : "Data tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => { void machines.refetch(); void monitors.refetch(); }}>Coba lagi</button></section>;
  }

  if (machines.isPending || monitors.isPending) return <section className="page"><h1 tabIndex={-1}>Ringkasan</h1><p className="loading-line">Memuat data…</p></section>;

  const dataMachines = machines.data ?? [];
  const dataMonitors = monitors.data ?? [];
  const groups = dataMachines.map((machine) => {
    const rows = sortMonitors(dataMonitors.filter((monitor) => monitor.machine_id === machine.id));
    const down = rows.filter((monitor) => serviceStatus(monitor) === "down").length;
    return { machine, rows, down };
  }).sort((a, b) => b.down - a.down || a.machine.name.localeCompare(b.machine.name, "id"));
  return (
    <section className="page overview-page">
      <header className="page-heading">
        <h1 tabIndex={-1}>Ringkasan</h1>
        <div className="summary-row">
          <div>
            <p className={`summary-line${downCount ? " summary-line--down" : ""}`}>{downCount ? <><span aria-hidden="true">✕</span> {downCount} layanan mati</> : unknownCount ? <><span aria-hidden="true">?</span> {unknownCount} layanan tidak pasti</> : <><span aria-hidden="true">✓</span> Tidak ada layanan mati</>}</p>
            {downCount > 0 && unknownCount > 0 && <span>{unknownCount} layanan tidak pasti</span>}
          </div>
          <button className="text-button" type="button" onClick={() => { void machines.refetch(); void monitors.refetch(); }}>Perbarui</button>
        </div>
      </header>
      {staleError && latestData > 0 ? <DataTimestamp updatedAt={latestData} error={staleError} /> : latestData > 0 ? <DataTimestamp updatedAt={latestData} /> : null}
      {dataMachines.length === 0 ? (
        <div className="empty-state">
          <h2>Belum ada server</h2>
          <p>Tambah server untuk mulai memantau layanan.</p>
        </div>
      ) : groups.map(({ machine, rows }) => {
        return (
          <section className="machine-group" key={machine.id} aria-labelledby={`machine-${machine.id}`}>
            <div className="machine-group-heading">
              <div>
                <h2 id={`machine-${machine.id}`}><button className="heading-button" type="button" onClick={() => onOpenMachine(machine.id)}>{machine.name}</button></h2>
                {machine.note && <p>{machine.note}</p>}
              </div>
              <button className="button button--small" type="button" onClick={() => onAddMonitor(machine.id)}>Tambah layanan</button>
            </div>
            {rows.length ? (
              <ServiceList monitors={rows} onOpen={onOpenMonitor} />
            ) : (
              <div className="empty-services"><span>Belum ada layanan</span><button className="text-button" type="button" onClick={() => onAddMonitor(machine.id)}>Tambah layanan</button></div>
            )}
          </section>
        );
      })}
    </section>
  );
}
