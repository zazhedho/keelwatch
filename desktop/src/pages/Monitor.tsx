import { useEffect, useRef, useState, type FormEvent } from "react";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { Notice } from "../components/Notice";
import { serviceStatus, StatusMark } from "../components/StatusMark";
import { api, fieldError, formError, isNotFound } from "../lib/api";
import { formatDateTime, formatDuration, formatUptime } from "../lib/format";
import { getData, getPage, SessionGate } from "../lib/queries";
import type { Check, Incident, Machine, Monitor as MonitorRecord, MonitorDetail } from "../lib/types";

const reasonText: Record<string, string> = {
  dns: "Nama layanan tidak ditemukan.",
  connect: "Gagal terhubung.",
  tls: "Sambungan aman gagal.",
  timeout: "Waktu sambung habis.",
  status: "Status HTTP tidak sesuai.",
  blocked_address: "Alamat ini tidak dapat dipantau.",
};

function reason(kind: string | null) {
  return kind ? reasonText[kind] ?? "Pemeriksaan gagal." : "Tidak pasti";
}

export function Monitor({
  id,
  gate,
  onBack,
}: {
  id: string;
  gate: SessionGate;
  onBack: (machineId?: string, message?: string) => void;
}) {
  const queryClient = useQueryClient();
  const monitor = useQuery({ queryKey: ["monitor", id], queryFn: () => getData<MonitorDetail>(gate, `/api/monitors/${id}`) });
  const machine = useQuery({
    queryKey: ["machine", monitor.data?.machine_id],
    queryFn: () => getData<Machine>(gate, `/api/machines/${monitor.data?.machine_id}`),
    enabled: !!monitor.data?.machine_id,
  });
  const checks = useInfiniteQuery({
    queryKey: ["checks", id],
    initialPageParam: 1,
    queryFn: ({ pageParam }) => getPage<Check>(gate, `/api/monitors/${id}/checks`, pageParam),
    getNextPageParam: (lastPage) => lastPage.next_page ? (lastPage.current_page ?? 1) + 1 : undefined,
  });
  const incidents = useInfiniteQuery({
    queryKey: ["incidents", id],
    initialPageParam: 1,
    queryFn: ({ pageParam }) => getPage<Incident>(gate, `/api/monitors/${id}/incidents`, pageParam),
    getNextPageParam: (lastPage) => lastPage.next_page ? (lastPage.current_page ?? 1) + 1 : undefined,
  });
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const handleMissing = () => {
    queryClient.removeQueries({ queryKey: ["monitor", id] });
    queryClient.removeQueries({ queryKey: ["checks", id] });
    queryClient.removeQueries({ queryKey: ["incidents", id] });
    void queryClient.invalidateQueries({ queryKey: ["monitors"] });
    void queryClient.invalidateQueries({ queryKey: ["machines"] });
    onBack(monitor.data?.machine_id, "Layanan tidak lagi tersedia.");
  };
  useEffect(() => {
    if ([monitor.error, machine.error, checks.error, incidents.error].some(isNotFound)) handleMissing();
  }, [monitor.error, machine.error, checks.error, incidents.error, monitor.data?.machine_id, id, onBack, queryClient]);
  const invalidateMonitorData = () => {
    void queryClient.invalidateQueries({ queryKey: ["monitor", id] });
    void queryClient.invalidateQueries({ queryKey: ["monitors"] });
    void queryClient.invalidateQueries({ queryKey: ["machines"] });
    void queryClient.invalidateQueries({ queryKey: ["checks", id] });
    void queryClient.invalidateQueries({ queryKey: ["incidents", id] });
  };
  const updateState = useMutation({
    mutationFn: (action: "pause" | "resume") => gate.run(async () => {
      const result = await api.request<MonitorRecord>("POST", `/api/monitors/${id}/${action}`);
      if (!result.data) throw new Error("missing monitor data");
      return result.data;
    }),
    onSuccess: (result) => {
      queryClient.setQueryData(["monitor", id], (current: MonitorDetail | undefined) => current ? { ...current, ...result } : current);
      invalidateMonitorData();
    },
  });
  const remove = useMutation({
    mutationFn: () => gate.run(async () => { await api.request("DELETE", `/api/monitors/${id}`); }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
      queryClient.removeQueries({ queryKey: ["monitor", id] });
      queryClient.removeQueries({ queryKey: ["checks", id] });
      queryClient.removeQueries({ queryKey: ["incidents", id] });
      onBack(monitor.data?.machine_id);
    },
    onError: (error) => { if (isNotFound(error)) handleMissing(); },
  });
  const record = monitor.data;
  const focused = useRef(false);
  useEffect(() => {
    if (record && !focused.current) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
      focused.current = true;
    }
  }, [record]);
  if (monitor.isPending) return <section className="page"><h1 tabIndex={-1}>Layanan</h1><p className="loading-line">Memuat layanan…</p></section>;
  if (!record) return <section className="page error-page"><h1 tabIndex={-1}>Layanan</h1><Notice>{formError(monitor.error) ?? "Layanan tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => void monitor.refetch()}>Coba lagi</button></section>;
  const status = serviceStatus(record.paused, record.state, record.last_checked_at);
  const checkRows = [...new Map((checks.data?.pages.flatMap((page) => page.data ?? []) ?? []).map((check) => [check.checked_at, check])).values()];
  const incidentRows = [...new Map((incidents.data?.pages.flatMap((page) => page.data ?? []) ?? []).map((incident) => [incident.id, incident])).values()];

  return (
    <section className="page detail-page monitor-page">
      <button className="text-button back-button" type="button" onClick={() => onBack(record.machine_id)}>Kembali ke {machine.data?.name ?? "server"}</button>
      {monitor.error && monitor.dataUpdatedAt > 0 && <DataTimestamp updatedAt={monitor.dataUpdatedAt} error={monitor.error} />}
      <header className="page-heading detail-heading">
        <div><h1 tabIndex={-1}>{record.name}</h1><StatusMark status={status} /></div>
        <div className="action-row">
          <button className="button button--small" type="button" onClick={() => setEditing(true)}>Ubah layanan</button>
          <button className="button button--small" type="button" disabled={updateState.isPending} onClick={() => { if (!updateState.isPending) updateState.mutate(record.paused ? "resume" : "pause"); }}>{record.paused ? "Lanjutkan" : "Jeda"}</button>
          <button className="button button--small" type="button" onClick={() => setConfirmDelete(true)}>Hapus layanan</button>
        </div>
      </header>
      {machine.error && machine.data && <DataTimestamp updatedAt={machine.dataUpdatedAt} error={machine.error} />}
      {updateState.error && <Notice>{formError(updateState.error) ?? "Status layanan gagal diubah."}</Notice>}
      <p className="service-address">{record.url}</p>
      <dl className="detail-metrics">
        <div><dt>Cek terakhir</dt><dd>{record.last_checked_at ? formatDateTime(record.last_checked_at) : "Belum diperiksa"}</dd></div>
        <div><dt>Waktu jawab</dt><dd>{record.last_latency_ms === null ? "–" : `${record.last_latency_ms} ms`}</dd></div>
        {record.down_since && status === "down" && <div><dt>Mati sejak</dt><dd>{formatDateTime(record.down_since)} · {formatDuration((Date.now() - Date.parse(record.down_since)) / 1000)}</dd></div>}
        {record.expected_status !== null && <div><dt>Status yang diharapkan</dt><dd>{record.expected_status}</dd></div>}
      </dl>
      <section className="detail-section" aria-labelledby="uptime-title">
        <h2 id="uptime-title">Persentase hidup</h2>
        <dl className="uptime-list"><div><dt>24 jam</dt><dd>{formatUptime(record.uptime.day)}</dd></div><div><dt>7 hari</dt><dd>{formatUptime(record.uptime.week)}</dd></div><div><dt>30 hari</dt><dd>{formatUptime(record.uptime.month)}</dd></div></dl>
      </section>
      <section className="detail-section" aria-labelledby="checks-title">
        <h2 id="checks-title">Hasil cek</h2>
        {checks.isError && !checks.data && <><Notice>{formError(checks.error) ?? "Hasil cek tidak bisa dimuat."}</Notice><button className="button button--small" type="button" onClick={() => void checks.refetch()}>Coba lagi</button></>}
        {checks.error && checks.data && <DataTimestamp updatedAt={checks.dataUpdatedAt} error={checks.error} />}
        {checkRows.length === 0 && !checks.isPending && <p className="empty-inline">Belum ada hasil cek.</p>}
        {checkRows.length > 0 && <div className="history-list">{checkRows.map((check) => <article className="history-row" key={check.checked_at}>
          <StatusMark status={check.outcome === "up" ? "up" : check.outcome === "down" ? "down" : "unknown"} />
          <span>{formatDateTime(check.checked_at)}</span><span>{check.latency_ms === null ? "–" : `${check.latency_ms} ms`}</span><span>{check.status_code ?? "–"}</span>{check.outcome !== "up" && <span>{reason(check.error_kind)}</span>}
        </article>)}</div>}
        {checks.hasNextPage && <button className="button button--small" type="button" disabled={checks.isFetching} onClick={() => { if (!checks.isFetching) void checks.fetchNextPage(); }}>{checks.isFetching ? "Memuat…" : "Muat lagi"}</button>}
      </section>
      <section className="detail-section" aria-labelledby="incidents-title">
        <h2 id="incidents-title">Riwayat gangguan</h2>
        {incidents.isError && !incidents.data && <><Notice>{formError(incidents.error) ?? "Riwayat gangguan tidak bisa dimuat."}</Notice><button className="button button--small" type="button" onClick={() => void incidents.refetch()}>Coba lagi</button></>}
        {incidents.error && incidents.data && <DataTimestamp updatedAt={incidents.dataUpdatedAt} error={incidents.error} />}
        {incidentRows.length === 0 && !incidents.isPending && <p className="empty-inline">Belum ada gangguan.</p>}
        {incidentRows.length > 0 && <div className="history-list">{incidentRows.map((incident) => <article className="history-row" key={incident.id}>
          {incident.ended_at ? <span className="status status--up"><span aria-hidden="true">✓</span> Selesai</span> : <StatusMark status="down" />}<span>{formatDateTime(incident.started_at)}{incident.ended_at ? ` – ${formatDateTime(incident.ended_at)}` : " – masih berlangsung"}</span><span>{reason(incident.error_kind)}</span><span>{incident.status_code ?? "–"}</span>
        </article>)}</div>}
        {incidents.hasNextPage && <button className="button button--small" type="button" disabled={incidents.isFetching} onClick={() => { if (!incidents.isFetching) void incidents.fetchNextPage(); }}>{incidents.isFetching ? "Memuat…" : "Muat lagi"}</button>}
      </section>
      {editing && <MonitorFormDialog gate={gate} machineId={record.machine_id} initial={record} onClose={() => setEditing(false)} onSaved={() => { setEditing(false); invalidateMonitorData(); }} />}
      {confirmDelete && <Dialog title="Hapus layanan" busy={remove.isPending} onClose={() => { if (!remove.isPending) setConfirmDelete(false); }}>
        <p>Layanan {record.name} akan dihapus bersama hasil cek dan riwayat gangguan.</p>
        {remove.error && <Notice>{formError(remove.error) ?? "Layanan tidak bisa dihapus."}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={remove.isPending} onClick={() => setConfirmDelete(false)}>Batal</button><button className="button button--danger" type="button" disabled={remove.isPending} onClick={() => { if (!remove.isPending) remove.mutate(); }}>{remove.isPending ? "Menghapus…" : "Hapus layanan"}</button></div>
      </Dialog>}
    </section>
  );
}

export function MonitorFormDialog({
  gate,
  machineId,
  initial,
  onClose,
  onSaved,
}: {
  gate: SessionGate;
  machineId: string;
  initial: MonitorRecord | null;
  onClose: () => void;
  onSaved: (monitor: MonitorRecord) => void;
}) {
  const [name, setName] = useState(initial?.name ?? "");
  const [url, setUrl] = useState(initial?.url ?? "");
  const [expectedStatus, setExpectedStatus] = useState(initial?.expected_status?.toString() ?? "");
  const statusInput = useRef<HTMLInputElement>(null);
  const [statusError, setStatusError] = useState("");
  const mutation = useMutation({
    mutationFn: () => gate.run(async () => {
      const expected = expectedStatus === "" && !statusInput.current?.validity.badInput ? null : Number(expectedStatus);
      const body = initial
        ? { name, url, expected_status: expected }
        : { machine_id: machineId, name, url, expected_status: expected };
      const result = await api.request<MonitorRecord>(initial ? "PUT" : "POST", initial ? `/api/monitors/${initial.id}` : "/api/monitors", body);
      if (!result.data) throw new Error("missing monitor data");
      return result.data;
    }),
    onSuccess: onSaved,
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (mutation.isPending) return;
    if (statusInput.current?.validity.badInput || (expectedStatus !== "" && (!/^\d+$/.test(expectedStatus) || Number(expectedStatus) < 100 || Number(expectedStatus) > 599))) {
      setStatusError("Status harus berupa bilangan bulat antara 100 dan 599.");
      statusInput.current?.focus();
      return;
    }
    setStatusError("");
    mutation.mutate();
  };
  return (
    <Dialog title={initial ? "Ubah layanan" : "Tambah layanan"} busy={mutation.isPending} onClose={() => { if (!mutation.isPending) onClose(); }}>
      <form onSubmit={submit} noValidate>
        <Field id="monitor-name" label="Nama layanan" required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(mutation.error, "name")} />
        <Field id="monitor-url" label="Alamat layanan" type="url" required maxLength={2048} autoComplete="url" spellCheck={false} value={url} onChange={(event) => setUrl(event.target.value)} error={fieldError(mutation.error, "url")} />
        <Field inputRef={statusInput} id="monitor-status" label="Status yang diharapkan (opsional)" type="number" min={100} max={599} step={1} value={expectedStatus} onChange={(event) => { setExpectedStatus(event.target.value); setStatusError(""); }} error={statusError || fieldError(mutation.error, "expected_status")} />
        {formError(mutation.error) && <Notice>{formError(mutation.error) ?? "Permintaan gagal."}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={mutation.isPending} onClick={onClose}>Batal</button><button className="button button--primary" type="submit" disabled={mutation.isPending}>{mutation.isPending ? "Menyimpan…" : "Simpan layanan"}</button></div>
      </form>
    </Dialog>
  );
}
