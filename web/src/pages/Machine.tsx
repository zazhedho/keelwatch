import { useEffect, useRef, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { Icon } from "../components/Icon";
import { Link } from "../components/Link";
import { FormNotice, Notice } from "../components/Notice";
import { ServiceCards } from "../components/ServiceList";
import { api, fieldError, formError, isNotFound } from "../lib/api";
import { useText } from "../lib/i18n";
import { getAll, getData, SessionGate } from "../lib/queries";
import { isCurrent } from "../lib/route";
import type { Machine as MachineRecord, Monitor } from "../lib/types";
import { serviceStatus, sortMonitors } from "../components/StatusMark";

export function Machine({
  id,
  gate,
  onAddMonitor,
  onBack,
}: {
  id: string;
  gate: SessionGate;
  onAddMonitor: (machineId: string) => void;
  onBack: (notice?: "serverGone") => void;
}) {
  const { t } = useText();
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
    if (isCurrent({ name: "machine", id })) onBack("serverGone");
  };
  useEffect(() => {
    if (isNotFound(machine.error)) handleMissing();
  }, [machine.error, id, onBack, queryClient]);
  const remove = useMutation({
    mutationFn: () => gate.run(async () => { await api.request("DELETE", `/api/machines/${id}`); }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      if (isCurrent({ name: "machine", id })) onBack();
    },
    onError: (error) => { if (isNotFound(error)) handleMissing(); },
  });
  const record = machine.data;
  const services = sortMonitors(monitors.data ?? []);
  const focused = useRef(false);
  useEffect(() => { document.title = record ? record.name : t.server.title; }, [record?.name, t.server.title]);
  useEffect(() => {
    if (record && !focused.current) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus({ preventScroll: true });
      focused.current = true;
    }
  }, [record]);
  if (machine.isPending) return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.server.title}</h1></div><p className="loading-line">{t.server.loading}</p></section>;
  if (!record) return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.server.title}</h1></div><Notice>{formError(t, machine.error) ?? t.server.failed}</Notice><button className="button" type="button" onClick={() => void machine.refetch()}>{t.common.retry}</button></section>;
  const statuses = services.filter((service) => !service.paused).map(serviceStatus);
  const tone = statuses.includes("down") ? "down" : statuses.length > 0 && !machine.error && !monitors.error && statuses.every((status) => status === "up") ? "up" : "calm";
  const serviceCount = record.monitors.up + record.monitors.down + record.monitors.pending + record.monitors.paused;

  return (
    <section className="page" data-tone={tone}>
      <div className="band band--deep">
        <Link className="text-button text-button--icon back-button" to={{ name: "overview" }} aria-label={t.server.back}><Icon name="back" />{t.overview.title}</Link>
        {machine.error && machine.dataUpdatedAt > 0 && <DataTimestamp updatedAt={machine.dataUpdatedAt} error={machine.error} />}
        <header className="page-heading">
          <div><h1 tabIndex={-1}>{record.name}</h1>{record.note && <p>{record.note}</p>}</div>
          <div className="action-row">
            <button className="text-button" type="button" onClick={() => { void machine.refetch(); void monitors.refetch(); }}>{t.common.refresh}</button>
            <button className="button button--light" type="button" aria-label={t.server.edit} onClick={() => setEditing(true)}>{t.server.editShort}</button>
          </div>
        </header>
      </div>
      <section className="service-group" aria-labelledby="machine-services-title">
        <div className="group-heading"><h2 id="machine-services-title">{t.server.services}</h2><button className="button button--soft button--icon" type="button" aria-label={t.service.add} onClick={() => onAddMonitor(id)}><Icon name="plus" />{t.service.short}</button></div>
        {monitors.isError && !monitors.data && <><Notice>{formError(t, monitors.error) ?? t.service.listFailed}</Notice><button className="button button--small" type="button" onClick={() => void monitors.refetch()}>{t.common.retry}</button></>}
        {monitors.error && monitors.data && <DataTimestamp updatedAt={monitors.dataUpdatedAt} error={monitors.error} />}
        {services.length > 0 && <ServiceCards monitors={services} />}
        {monitors.data?.length === 0 && <p className="sheet empty-sheet">{t.server.empty}</p>}
      </section>
      <button className="text-button text-button--danger" type="button" onClick={() => setConfirmDelete(true)}>{t.server.remove}</button>
      {editing && <MachineFormDialog gate={gate} initial={record} onClose={() => setEditing(false)} onSaved={() => { setEditing(false); void queryClient.invalidateQueries({ queryKey: ["machine", id] }); void queryClient.invalidateQueries({ queryKey: ["machines"] }); }} />}
      {confirmDelete && <Dialog title={t.server.remove} busy={remove.isPending} onClose={() => { if (!remove.isPending) setConfirmDelete(false); }}>
        <p>{t.server.removeText(record.name, serviceCount)}</p>
        {machine.error && <Notice>{t.server.countUncertain}</Notice>}
        {remove.error && <Notice>{formError(t, remove.error) ?? t.server.removeFailed}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={remove.isPending} onClick={() => setConfirmDelete(false)}>{t.common.cancel}</button><button className="button button--danger" type="button" disabled={remove.isPending || !!machine.error} onClick={() => { if (!remove.isPending && !machine.error) remove.mutate(); }}>{remove.isPending ? t.common.deleting : t.server.remove}</button></div>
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
  onSaved: (machine: MachineRecord, shouldNavigate: boolean) => void;
}) {
  const { t } = useText();
  const [name, setName] = useState(initial?.name ?? "");
  const [note, setNote] = useState(initial?.note ?? "");
  const [actionPath] = useState(() => window.location.pathname);
  const mutation = useMutation({
    mutationFn: () => gate.run(async () => {
      const result = await api.request<MachineRecord>(initial ? "PUT" : "POST", initial ? `/api/machines/${initial.id}` : "/api/machines", { name, note });
      if (!result.data) throw new Error("missing machine data");
      return result.data;
    }),
    onSuccess: (machine) => onSaved(machine, initial !== null || window.location.pathname === actionPath),
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (!mutation.isPending) mutation.mutate(); };
  return (
    <Dialog title={initial ? t.server.edit : t.server.add} busy={mutation.isPending} onClose={() => { if (!mutation.isPending) onClose(); }}>
      <form onSubmit={submit} noValidate>
        <Field id="machine-name" label={t.server.name} required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(t, mutation.error, "name")} />
        <Field id="machine-note" label={t.server.note} multiline maxLength={500} value={note} onChange={(event) => setNote(event.target.value)} error={fieldError(t, mutation.error, "note")} />
        <FormNotice error={mutation.error} />
        <div className="dialog-actions"><button className="button" type="button" disabled={mutation.isPending} onClick={onClose}>{t.common.cancel}</button><button className="button button--primary" type="submit" disabled={mutation.isPending}>{mutation.isPending ? t.common.saving : t.server.save}</button></div>
      </form>
    </Dialog>
  );
}
