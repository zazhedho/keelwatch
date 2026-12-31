import { useEffect, useRef, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { Notice } from "../components/Notice";
import { ServiceRow } from "../components/ServiceRow";
import { api, fieldError, formError, isNotFound } from "../lib/api";
import { getAll, getData, SessionGate } from "../lib/queries";
import type { Machine as MachineRecord, Monitor } from "../lib/types";
import { sortMonitors } from "../components/StatusMark";

export function Machine({
  id,
  gate,
  onOpenMonitor,
  onAddMonitor,
  onBack,
}: {
  id: string;
  gate: SessionGate;
  onOpenMonitor: (id: string) => void;
  onAddMonitor: (machineId: string) => void;
  onBack: (message?: string) => void;
}) {
  const queryClient = useQueryClient();
  const machine = useQuery({ queryKey: ["machine", id], queryFn: () => getData<MachineRecord>(gate, `/api/machines/${id}`) });
  const monitors = useQuery({ queryKey: ["monitors", id], queryFn: () => getAll<Monitor>(gate, `/api/monitors?machine_id=${id}`) });
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const handleMissing = () => {
    queryClient.removeQueries({ queryKey: ["machine", id] });
    queryClient.removeQueries({ queryKey: ["monitors", id] });
    void queryClient.invalidateQueries({ queryKey: ["machines"] });
    void queryClient.invalidateQueries({ queryKey: ["monitors"] });
    onBack("Server tidak lagi tersedia.");
  };
  useEffect(() => {
    if (isNotFound(machine.error)) handleMissing();
  }, [machine.error, id, onBack, queryClient]);
  const remove = useMutation({
    mutationFn: () => gate.run(async () => { await api.request("DELETE", `/api/machines/${id}`); }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      onBack();
    },
    onError: (error) => { if (isNotFound(error)) handleMissing(); },
  });
  const record = machine.data;
  const services = sortMonitors(monitors.data ?? []);
  const focused = useRef(false);
  useEffect(() => {
    if (record && !focused.current) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
      focused.current = true;
    }
  }, [record]);
  if (machine.isPending) return <section className="page"><h1 tabIndex={-1}>Server</h1><p className="loading-line">Memuat server…</p></section>;
  if (!record) return <section className="page error-page"><h1 tabIndex={-1}>Server</h1><Notice>{formError(machine.error) ?? "Server tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => void machine.refetch()}>Coba lagi</button></section>;
  const serviceCount = record.monitors.up + record.monitors.down + record.monitors.pending + record.monitors.paused;

  return (
    <section className="page detail-page">
      <button className="text-button back-button" type="button" onClick={() => onBack()}>Kembali ke ringkasan</button>
      {machine.error && machine.dataUpdatedAt > 0 && <DataTimestamp updatedAt={machine.dataUpdatedAt} error={machine.error} />}
      <header className="page-heading detail-heading">
        <div><h1 tabIndex={-1}>{record.name}</h1>{record.note && <p>{record.note}</p>}</div>
        <div className="action-row">
          <button className="text-button" type="button" onClick={() => { void machine.refetch(); void monitors.refetch(); }}>Perbarui</button>
          <button className="button button--small" type="button" onClick={() => setEditing(true)}>Ubah server</button>
          <button className="button button--small" type="button" onClick={() => setConfirmDelete(true)}>Hapus server</button>
        </div>
      </header>
      <section className="detail-section" aria-labelledby="machine-services-title">
        <div className="section-heading"><h2 id="machine-services-title">Layanan</h2><button className="button button--small" type="button" onClick={() => onAddMonitor(id)}>Tambah layanan</button></div>
        {monitors.isError && !monitors.data && <><Notice>{formError(monitors.error) ?? "Layanan tidak bisa dimuat."}</Notice><button className="button button--small" type="button" onClick={() => void monitors.refetch()}>Coba lagi</button></>}
        {monitors.error && monitors.data && <DataTimestamp updatedAt={monitors.dataUpdatedAt} error={monitors.error} />}
        {services.length ? <div className="service-list">{services.map((item) => <ServiceRow key={item.id} monitor={item} onOpen={() => onOpenMonitor(item.id)} />)}</div> : <p className="empty-inline">Belum ada layanan. Tambahkan layanan untuk mulai mengecek server.</p>}
      </section>
      {editing && <MachineFormDialog gate={gate} initial={record} onClose={() => setEditing(false)} onSaved={() => { setEditing(false); void queryClient.invalidateQueries({ queryKey: ["machine", id] }); void queryClient.invalidateQueries({ queryKey: ["machines"] }); }} />}
      {confirmDelete && <Dialog title="Hapus server" busy={remove.isPending} onClose={() => { if (!remove.isPending) setConfirmDelete(false); }}>
        <p>Server {record.name} dan {serviceCount} layanan akan dihapus.</p>
        {machine.error && <Notice>Jumlah layanan belum dapat dipastikan. Perbarui data sebelum menghapus server.</Notice>}
        {remove.error && <Notice>{formError(remove.error) ?? "Server tidak bisa dihapus."}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={remove.isPending} onClick={() => setConfirmDelete(false)}>Batal</button><button className="button button--danger" type="button" disabled={remove.isPending || !!machine.error} onClick={() => { if (!remove.isPending && !machine.error) remove.mutate(); }}>{remove.isPending ? "Menghapus…" : "Hapus server"}</button></div>
      </Dialog>}
    </section>
  );
}

export function MachineFormDialog({
  gate,
  initial,
  onClose,
  onSaved,
}: {
  gate: SessionGate;
  initial: MachineRecord | null;
  onClose: () => void;
  onSaved: (machine: MachineRecord) => void;
}) {
  const [name, setName] = useState(initial?.name ?? "");
  const [note, setNote] = useState(initial?.note ?? "");
  const mutation = useMutation({
    mutationFn: () => gate.run(async () => {
      const result = await api.request<MachineRecord>(initial ? "PUT" : "POST", initial ? `/api/machines/${initial.id}` : "/api/machines", { name, note });
      if (!result.data) throw new Error("missing machine data");
      return result.data;
    }),
    onSuccess: onSaved,
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (!mutation.isPending) mutation.mutate(); };
  return (
    <Dialog title={initial ? "Ubah server" : "Tambah server"} busy={mutation.isPending} onClose={() => { if (!mutation.isPending) onClose(); }}>
      <form onSubmit={submit} noValidate>
        <Field id="machine-name" label="Nama server" required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(mutation.error, "name")} />
        <Field id="machine-note" label="Catatan" multiline maxLength={500} value={note} onChange={(event) => setNote(event.target.value)} error={fieldError(mutation.error, "note")} />
        {formError(mutation.error) && <Notice>{formError(mutation.error) ?? "Permintaan gagal."}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={mutation.isPending} onClick={onClose}>Batal</button><button className="button button--primary" type="submit" disabled={mutation.isPending}>{mutation.isPending ? "Menyimpan…" : "Simpan server"}</button></div>
      </form>
    </Dialog>
  );
}
