import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { LanguageSwitch } from "../components/LanguageSwitch";
import { FormNotice, Notice } from "../components/Notice";
import { api, fieldError, formError } from "../lib/api";
import { pickedLanguage, useText } from "../lib/i18n";
import { getData, languageSave, SessionGate } from "../lib/queries";
import { usePage } from "../lib/route";
import type { Profile, Session } from "../lib/types";

export function Account({ gate, profile }: { gate: SessionGate; profile: Profile }) {
  const { t, format, language: current } = useText();
  const queryClient = useQueryClient();
  const [, setPage] = usePage();
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: () => getData<Session[]>(gate, "/api/auth/sessions") });
  const [changingPassword, setChangingPassword] = useState(false);
  const [passwordChanged, setPasswordChanged] = useState(false);
  const saveLanguage = useMutation({
    ...languageSave(gate),
    onMutate: () => {
      pickedLanguage.clear();
      return queryClient.cancelQueries({ queryKey: ["settings"] });
    },
    onSuccess: (settings) => queryClient.setQueryData(["settings"], settings),
  });
  const signOut = useMutation({
    mutationFn: () => gate.run(() => api.logout()),
    onSuccess: () => { gate.expire(); setPage({ name: "overview" }, { replace: true }); },
  });
  const refreshSessions = () => queryClient.invalidateQueries({ queryKey: ["sessions"] });
  const endSession = useMutation({
    mutationFn: (session: Session) => gate.run(async () => { await api.request("DELETE", `/api/auth/sessions/${session.id}`); }),
    onSuccess: refreshSessions,
  });
  const endOthers = useMutation({
    mutationFn: () => gate.run(async () => { await api.request("DELETE", "/api/auth/sessions"); }),
    onSuccess: refreshSessions,
  });
  const ending = endSession.isPending || endOthers.isPending;
  const endError = endSession.error ?? endOthers.error;

  return <>
    <div className="account-cards">
      <div className="sheet">
        <div className="setting-row">
          <div><h2>{profile.name}</h2><p>{profile.email}</p></div>
          <button className="button button--small" type="button" disabled={signOut.isPending} onClick={() => signOut.mutate()}>{signOut.isPending ? t.settings.signingOut : t.settings.signOut}</button>
        </div>
        {signOut.error && <Notice>{t.settings.signOutFailed}</Notice>}
        <div className="setting-row">
          <div><h2>{t.language.label}</h2><p>{t.language.hint}</p></div>
          <LanguageSwitch disabled={saveLanguage.isPending} onChange={(language) => { if (language !== current) saveLanguage.mutate(language); }} />
        </div>
        {saveLanguage.error && <Notice>{formError(t, saveLanguage.error) ?? t.language.failed}</Notice>}
        <div className="setting-row">
          <div><h2>{t.settings.password}</h2><p>{t.settings.passwordHint}</p></div>
          <button className="button button--small" type="button" aria-label={t.settings.changePassword} onClick={() => { setPasswordChanged(false); setChangingPassword(true); }}>{t.settings.change}</button>
        </div>
        {passwordChanged && <Notice tone="info">{t.settings.passwordChanged}</Notice>}
      </div>
      <section className="sheet" aria-labelledby="sessions-title">
        <div className="section-heading"><h2 id="sessions-title">{t.settings.devices}</h2>{sessions.data?.some((session) => !session.current) && <button className="text-button" type="button" disabled={ending} onClick={() => endOthers.mutate()}>{t.settings.endOthers}</button>}</div>
        {sessions.isPending && <p className="loading-line">{t.settings.devicesLoading}</p>}
        {sessions.isError && !sessions.data && <><Notice>{formError(t, sessions.error) ?? t.settings.devicesFailed}</Notice><button className="button" type="button" onClick={() => void sessions.refetch()}>{t.common.retry}</button></>}
        {sessions.error && sessions.data && <DataTimestamp updatedAt={sessions.dataUpdatedAt} error={sessions.error} />}
        {endError && <Notice>{formError(t, endError) ?? t.settings.endFailed}</Notice>}
        {sessions.data?.length === 0 && <p className="empty-inline">{t.settings.devicesEmpty}</p>}
        {sessions.data?.map((session) => {
          const device = session.user_agent || t.settings.otherDevice;
          return <article className="setting-row" key={session.id}>
            <div><h3>{session.current ? t.settings.thisDevice : device}</h3><p>{session.ip}</p><p>{t.settings.deviceTimes(format.dateTime(session.login_at), format.dateTime(session.last_activity))}</p></div>
            {!session.current && <button className="button button--small" type="button" disabled={ending} aria-label={t.settings.endSession(device)} onClick={() => endSession.mutate(session)}>{t.settings.endSessionShort}</button>}
          </article>;
        })}
      </section>
    </div>
    {changingPassword && <PasswordDialog gate={gate} onClose={() => setChangingPassword(false)} onSaved={() => { setChangingPassword(false); setPasswordChanged(true); void refreshSessions(); }} />}
  </>;
}

function PasswordDialog({ gate, onClose, onSaved }: { gate: SessionGate; onClose: () => void; onSaved: () => void }) {
  const { t } = useText();
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const change = useMutation({
    mutationFn: () => gate.run(() => api.changePassword(currentPassword, newPassword)),
    onSuccess: onSaved,
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (!change.isPending) change.mutate(); };
  return <Dialog title={t.settings.changePassword} busy={change.isPending} onClose={onClose}>
    <form onSubmit={submit} noValidate>
      <Field id="current-password" label={t.settings.currentPassword} type="password" autoComplete="current-password" required value={currentPassword} onChange={(event) => setCurrentPassword(event.target.value)} error={fieldError(t, change.error, "current_password")} />
      <Field id="new-password" label={t.settings.newPassword} type="password" autoComplete="new-password" required value={newPassword} onChange={(event) => setNewPassword(event.target.value)} hint={t.settings.passwordRules} error={fieldError(t, change.error, "new_password")} />
      <FormNotice error={change.error} />
      <div className="dialog-actions"><button className="button" type="button" disabled={change.isPending} onClick={onClose}>{t.common.cancel}</button><button className="button button--primary" type="submit" disabled={change.isPending}>{change.isPending ? t.common.saving : t.settings.savePassword}</button></div>
    </form>
  </Dialog>;
}
