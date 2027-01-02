import { useEffect, useRef, useState, type FormEvent } from "react";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { Icon } from "../components/Icon";
import { Link } from "../components/Link";
import { LatencyChart } from "../components/LatencyChart";
import { FormNotice, Notice } from "../components/Notice";
import { causeText, outageReason, serviceStatus, StatusMark, statusTone } from "../components/StatusMark";
import { api, fieldError, formError, isNotFound } from "../lib/api";
import { secondsSince } from "../lib/format";
import { useText, type Text } from "../lib/i18n";
import { getData, getPage, SessionGate } from "../lib/queries";
import { isCurrent } from "../lib/route";
import type { Check, Incident, Latency, Machine, Monitor as MonitorRecord, MonitorDetail } from "../lib/types";

const recorded = (t: Text, kind: string | null, code: number | null) =>
  [kind && causeText(t, kind, code), code !== null && kind !== "status" && t.cause.status(code)].filter(Boolean).join(". ");

export function Monitor({
  id,
  gate,
  onBack,
}: {
  id: string;
  gate: SessionGate;
  onBack: (machineId?: string, notice?: "serviceGone") => void;
}) {
  const { t, format } = useText();
  const queryClient = useQueryClient();
  const [showChecks, setShowChecks] = useState(false);
  const monitor = useQuery({ queryKey: ["monitor", id], queryFn: () => getData<MonitorDetail>(gate, `/api/monitors/${id}`) });
  const machine = useQuery({
    queryKey: ["machine", monitor.data?.machine_id],
    queryFn: () => getData<Machine>(gate, `/api/machines/${monitor.data?.machine_id}`),
    enabled: !!monitor.data?.machine_id,
  });
  const latency = useQuery({ queryKey: ["latency", id], queryFn: () => getData<Latency>(gate, `/api/monitors/${id}/latency`) });
  const checks = useInfiniteQuery({
    enabled: showChecks,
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
    if (isCurrent({ name: "monitor", id })) onBack(monitor.data?.machine_id, "serviceGone");
  };
  useEffect(() => {
    if ([monitor.error, machine.error, checks.error, incidents.error].some(isNotFound)) handleMissing();
  }, [monitor.error, machine.error, checks.error, incidents.error, monitor.data?.machine_id, id, onBack, queryClient]);
  const invalidateMonitorData = () => {
    void queryClient.invalidateQueries({ queryKey: ["monitor", id] });
    void queryClient.invalidateQueries({ queryKey: ["monitors"] });
    void queryClient.invalidateQueries({ queryKey: ["machines"] });
    void queryClient.invalidateQueries({ queryKey: ["checks", id] });
    void queryClient.invalidateQueries({ queryKey: ["latency", id] });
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
      if (isCurrent({ name: "monitor", id })) onBack(monitor.data?.machine_id);
    },
    onError: (error) => { if (isNotFound(error)) handleMissing(); },
  });
  const record = monitor.data;
  const focused = useRef(false);
  useEffect(() => { document.title = record ? record.name : t.service.title; }, [record?.name, t.service.title]);
  useEffect(() => {
    if (record && !focused.current) {
      document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus({ preventScroll: true });
      focused.current = true;
    }
  }, [record]);
  if (monitor.isPending) return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.service.title}</h1></div><p className="loading-line">{t.service.loading}</p></section>;
  if (!record) return <section className="page"><div className="band"><h1 tabIndex={-1}>{t.service.title}</h1></div><Notice>{formError(t, monitor.error) ?? t.service.failed}</Notice><button className="button" type="button" onClick={() => void monitor.refetch()}>{t.common.retry}</button></section>;
  const status = serviceStatus(record);
  const checkRows = [...new Map((checks.data?.pages.flatMap((page) => page.data ?? []) ?? []).map((check) => [check.checked_at, check])).values()];
  const incidentRows = [...new Map((incidents.data?.pages.flatMap((page) => page.data ?? []) ?? []).map((incident) => [incident.id, incident])).values()];

  const back = <Link className="text-button text-button--icon back-button" to={{ name: "machine", id: record.machine_id }} aria-label={t.service.back(machine.data?.name ?? t.service.backFallback)}><Icon name="back" />{machine.data?.name ?? t.server.title}</Link>;
  const situation = {
    down: [t.detail.downFor(format.duration(secondsSince(record.down_since ?? ""))), outageReason(t, format, record)],
    up: [t.status.up, t.detail.upText(format.latency(record.last_latency_ms))],
    paused: [t.status.paused, t.detail.pausedText],
    first: [t.status.first, t.detail.waitingText],
    waiting: [t.status.waiting, t.detail.waitingText],
    unknown: [t.status.unknown, t.detail.unknownText],
  }[status];

  return (
    <section className="page" data-tone={monitor.error && status === "up" ? "calm" : statusTone(status)}>
      <div className="band band--facts">
        {back}
        {monitor.error && monitor.dataUpdatedAt > 0 && <DataTimestamp updatedAt={monitor.dataUpdatedAt} error={monitor.error} />}
        <header className="page-heading">
          <div><h1 tabIndex={-1}>{record.name}</h1><p>{record.url}</p></div>
          <div className="action-row">
            <button className="button button--light" type="button" disabled={updateState.isPending} onClick={() => { if (!updateState.isPending) updateState.mutate(record.paused ? "resume" : "pause"); }}>{record.paused ? t.service.resume : t.service.pause}</button>
            <button className="button button--light" type="button" aria-label={t.service.edit} onClick={() => setEditing(true)}>{t.service.editShort}</button>
          </div>
        </header>
        {machine.error && machine.data && <DataTimestamp updatedAt={machine.dataUpdatedAt} error={machine.error} />}
        {updateState.error && <Notice>{formError(t, updateState.error) ?? t.service.stateFailed}</Notice>}
        <section className="situation" aria-label={t.list.status}><strong>{situation[0]}</strong><span>{situation[1]}</span></section>
      </div>
      <dl className="sheet facts" aria-label={t.detail.uptime}>
        <div><dt>{t.detail.uptime}, {t.detail.day}</dt><dd>{format.uptime(record.uptime.day)}</dd></div>
        <div><dt>{t.detail.week}</dt><dd>{format.uptime(record.uptime.week)}</dd></div>
        <div><dt>{t.detail.month}</dt><dd>{format.uptime(record.uptime.month)}</dd></div>
        <div><dt>{t.detail.lastCheck}</dt><dd>{record.last_checked_at ? format.moment(record.last_checked_at) : t.detail.never}</dd></div>
        {record.expected_status !== null && <div><dt>{t.detail.expected}</dt><dd>{record.expected_status}</dd></div>}
      </dl>
      {!isNotFound(latency.error) && <section className="sheet" aria-labelledby="latency-title">
        <h2 id="latency-title">{t.chart.title}</h2>
        {latency.isPending && <p className="loading-line">{t.common.loading}</p>}
        {latency.isError && !latency.data && <><Notice>{formError(t, latency.error) ?? t.chart.failed}</Notice><button className="button button--small" type="button" onClick={() => void latency.refetch()}>{t.common.retry}</button></>}
        {latency.error && latency.data && <DataTimestamp updatedAt={latency.dataUpdatedAt} error={latency.error} />}
        {latency.data && <LatencyChart latency={latency.data} />}
      </section>}
      <section className="sheet" aria-labelledby="incidents-title">
        <h2 id="incidents-title">{t.incidents.title}</h2>
        {incidents.isError && !incidents.data && <><Notice>{formError(t, incidents.error) ?? t.incidents.failed}</Notice><button className="button button--small" type="button" onClick={() => void incidents.refetch()}>{t.common.retry}</button></>}
        {incidents.error && incidents.data && <DataTimestamp updatedAt={incidents.dataUpdatedAt} error={incidents.error} />}
        {incidents.data && incidentRows.length === 0 && <p className="empty-inline">{t.incidents.empty}</p>}
        {incidentRows.map((incident) => <article className="incident-row" key={incident.id}>
          <div><h3 className={incident.ended_at ? undefined : "ongoing"}>{incident.ended_at ? t.incidents.ended(format.duration((Date.parse(incident.ended_at) - Date.parse(incident.started_at)) / 1000)) : t.incidents.ongoing(format.duration(secondsSince(incident.started_at)))}</h3><p>{recorded(t, incident.error_kind, incident.status_code)}</p></div>
          <p><time dateTime={incident.started_at}>{format.dateTime(incident.started_at)}</time>{incident.ended_at && <> – <time dateTime={incident.ended_at}>{format.dateTime(incident.ended_at)}</time></>}</p>
        </article>)}
        {incidents.hasNextPage && <button className="button button--small" type="button" disabled={incidents.isFetching} onClick={() => { if (!incidents.isFetching) void incidents.fetchNextPage(); }}>{incidents.isFetching ? t.common.loading : t.common.loadMore}</button>}
      </section>
      <section className="sheet" aria-label={t.checks.title}>
        <button className="text-button" type="button" aria-expanded={showChecks} onClick={() => setShowChecks((value) => !value)}>{showChecks ? t.checks.hide : t.checks.show}</button>
        {showChecks && <>
          {checks.isPending && <p className="loading-line">{t.common.loading}</p>}
          {checks.isError && !checks.data && <><Notice>{formError(t, checks.error) ?? t.checks.failed}</Notice><button className="button button--small" type="button" onClick={() => void checks.refetch()}>{t.common.retry}</button></>}
          {checks.error && checks.data && <DataTimestamp updatedAt={checks.dataUpdatedAt} error={checks.error} />}
          {checks.data && checkRows.length === 0 && <p className="empty-inline">{t.checks.empty}</p>}
          {checkRows.map((check) => <article className="check-row" key={check.checked_at}>
            <StatusMark status={check.outcome} /><time dateTime={check.checked_at}>{format.dateTime(check.checked_at)}</time><span>{format.latency(check.latency_ms)}</span>
            <span>{recorded(t, check.error_kind, check.status_code) || (check.outcome !== "up" && t.cause.uncertain)}</span>
          </article>)}
          {checks.hasNextPage && <button className="button button--small" type="button" disabled={checks.isFetching} onClick={() => { if (!checks.isFetching) void checks.fetchNextPage(); }}>{checks.isFetching ? t.common.loading : t.common.loadMore}</button>}
        </>}
      </section>
      <button className="text-button text-button--danger" type="button" onClick={() => setConfirmDelete(true)}>{t.service.remove}</button>
      {editing && <MonitorFormDialog gate={gate} machineId={record.machine_id} initial={record} onClose={() => setEditing(false)} onSaved={() => { setEditing(false); invalidateMonitorData(); }} />}
      {confirmDelete && <Dialog title={t.service.remove} busy={remove.isPending} onClose={() => { if (!remove.isPending) setConfirmDelete(false); }}>
        <p>{t.service.removeText(record.name)}</p>
        {remove.error && <Notice>{formError(t, remove.error) ?? t.service.removeFailed}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={remove.isPending} onClick={() => setConfirmDelete(false)}>{t.common.cancel}</button><button className="button button--danger" type="button" disabled={remove.isPending} onClick={() => { if (!remove.isPending) remove.mutate(); }}>{remove.isPending ? t.common.deleting : t.service.remove}</button></div>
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
  onSaved: (monitor: MonitorRecord, shouldNavigate: boolean) => void;
}) {
  const { t } = useText();
  const [name, setName] = useState(initial?.name ?? "");
  const [url, setUrl] = useState(initial?.url ?? "");
  const [expectedStatus, setExpectedStatus] = useState(initial?.expected_status?.toString() ?? "");
  const [actionPath] = useState(() => window.location.pathname);
  const statusInput = useRef<HTMLInputElement>(null);
  const [statusError, setStatusError] = useState(false);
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
    onSuccess: (monitor) => onSaved(monitor, initial !== null || window.location.pathname === actionPath),
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (mutation.isPending) return;
    if (statusInput.current?.validity.badInput || (expectedStatus !== "" && (!/^\d+$/.test(expectedStatus) || Number(expectedStatus) < 100 || Number(expectedStatus) > 599))) {
      setStatusError(true);
      statusInput.current?.focus();
      return;
    }
    setStatusError(false);
    mutation.mutate();
  };
  return (
    <Dialog title={initial ? t.service.edit : t.service.add} busy={mutation.isPending} onClose={() => { if (!mutation.isPending) onClose(); }}>
      <form onSubmit={submit} noValidate>
        <Field id="monitor-name" label={t.service.name} required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(t, mutation.error, "name")} />
        <Field id="monitor-url" label={t.service.url} type="url" required maxLength={2048} autoComplete="url" spellCheck={false} value={url} onChange={(event) => setUrl(event.target.value)} error={fieldError(t, mutation.error, "url")} />
        <Field inputRef={statusInput} id="monitor-status" label={t.service.expected} type="number" min={100} max={599} step={1} value={expectedStatus} onChange={(event) => { setExpectedStatus(event.target.value); setStatusError(false); }} error={statusError ? t.invalidStatus : fieldError(t, mutation.error, "expected_status")} />
        <FormNotice error={mutation.error} />
        <div className="dialog-actions"><button className="button" type="button" disabled={mutation.isPending} onClick={onClose}>{t.common.cancel}</button><button className="button button--primary" type="submit" disabled={mutation.isPending}>{mutation.isPending ? t.common.saving : t.service.save}</button></div>
      </form>
    </Dialog>
  );
}
