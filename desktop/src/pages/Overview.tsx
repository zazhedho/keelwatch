import { useQuery } from "@tanstack/react-query";

import { Notice } from "../components/Notice";
import { ServiceRow } from "../components/ServiceRow";
import { serviceStatus } from "../components/StatusMark";
import { formatClock } from "../lib/format";
import { getAll, SessionGate } from "../lib/queries";
import type { Machine, Monitor } from "../lib/types";

const order = { down: 0, waiting: 1, up: 2, paused: 3 } as const;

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
  const downCount = monitors.data?.filter((monitor) => serviceStatus(monitor.paused, monitor.state, monitor.last_checked_at) === "down").length ?? 0;
  const offline = [machines.error, monitors.error].some((error) => error && "kind" in error && error.kind === "offline");
  const hasData = machines.data !== undefined || monitors.data !== undefined;
  const timestamps = [machines.dataUpdatedAt, monitors.dataUpdatedAt].filter((value) => value > 0);
  const latestData = timestamps.length ? Math.min(...timestamps) : 0;

  if (!hasData && (machines.isError || monitors.isError)) {
    const error = machines.error ?? monitors.error;
    return <section className="page error-page"><h1>Ringkasan</h1><Notice>{error && "kind" in error && error.kind === "offline" ? "Server tidak bisa dihubungi" : "Data tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => { void machines.refetch(); void monitors.refetch(); }}>Coba lagi</button></section>;
  }

  if (machines.isPending || monitors.isPending) return <section className="page"><h1>Ringkasan</h1><p className="loading-line">Memuat data…</p></section>;

  const dataMachines = machines.data ?? [];
  const dataMonitors = monitors.data ?? [];
  return (
    <section className="page overview-page">
      <header className="page-heading">
        <h1>Ringkasan</h1>
        <div className="summary-row"><p className="summary-line">{downCount ? `${downCount} layanan mati` : "Tidak ada layanan mati"}</p><button className="text-button" type="button" onClick={() => { void machines.refetch(); void monitors.refetch(); }}>Perbarui</button></div>
      </header>
      {offline && latestData > 0 && <Notice tone="info">Data terakhir pukul {formatClock(latestData)}. Server tidak bisa dihubungi.</Notice>}
      {dataMachines.length === 0 ? (
        <div className="empty-state">
          <h2>Belum ada server</h2>
          <p>Tambah server untuk mulai memantau layanan.</p>
        </div>
      ) : dataMachines.map((machine) => {
        const rows = dataMonitors
          .filter((monitor) => monitor.machine_id === machine.id)
          .sort((a, b) => order[serviceStatus(a.paused, a.state, a.last_checked_at)] - order[serviceStatus(b.paused, b.state, b.last_checked_at)] || a.name.localeCompare(b.name, "id"));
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
              <div className="service-list">
                {rows.map((monitor) => <ServiceRow key={monitor.id} monitor={monitor} onOpen={() => onOpenMonitor(monitor.id)} />)}
              </div>
            ) : (
              <div className="empty-services"><span>Belum ada layanan</span><button className="text-button" type="button" onClick={() => onAddMonitor(machine.id)}>Tambah layanan</button></div>
            )}
          </section>
        );
      })}
    </section>
  );
}
