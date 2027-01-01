import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { Field } from "../components/Field";
import { DataTimestamp } from "../components/DataTimestamp";
import { Icon } from "../components/Icon";
import { FormNotice, Notice } from "../components/Notice";
import { api, AppError, fieldError, formError } from "../lib/api";
import { useText } from "../lib/i18n";
import { getAll, SessionGate } from "../lib/queries";
import { can } from "../lib/permissions";
import type { Profile, User } from "../lib/types";

export function Users({ gate, profile }: { gate: SessionGate; profile: Profile }) {
  const { t, format } = useText();
  const canList = can(profile, "users:list");
  const canInvite = can(profile, "users:create");
  const users = useQuery({ queryKey: ["users"], queryFn: () => getAll<User>(gate, "/api/users"), enabled: canList });
  const [inviting, setInviting] = useState(false);
  const resend = useMutation({ mutationFn: (email: string) => gate.run(() => api.forgotPassword(email)) });

  return <section className="sheet" aria-labelledby="users-title">
    <div className="section-heading">
      <h2 id="users-title">{canList && users.data ? t.users.count(users.data.length) : t.users.title}</h2>
      {canInvite && <button className="button button--small button--icon" type="button" onClick={() => setInviting(true)}><Icon name="plus" />{t.users.invite}</button>}
    </div>
    {canList && <>
      {resend.isSuccess && <Notice tone="info">{t.users.requestedFor(resend.variables)}</Notice>}
      <FormNotice error={resend.error} />
      {users.isPending && <p className="loading-line">{t.users.loading}</p>}
      {users.isError && !users.data && <><Notice>{formError(t, users.error) ?? t.users.failed}</Notice><button className="button" type="button" onClick={() => void users.refetch()}>{t.common.retry}</button></>}
      {users.error && users.data && <DataTimestamp updatedAt={users.dataUpdatedAt} error={users.error} />}
      {users.data?.length === 0 && <p className="empty-inline">{t.users.empty}</p>}
      {users.data?.map((user) => <article className="setting-row" key={user.id}>
        <div><h3>{user.name}</h3><p>{user.email}</p><p>{t.users.joined(user.role.display_name, format.dateTime(user.created_at))}</p></div>
        {canInvite && user.id !== profile.id && <button className="button button--small" type="button" aria-label={t.users.resendTo(user.name)} disabled={resend.isPending} onClick={() => resend.mutate(user.email)}>{t.users.resend}</button>}
      </article>)}
    </>}
    {canInvite && inviting && <InviteDialog gate={gate} onClose={() => setInviting(false)} />}
  </section>;
}

function InviteDialog({ gate, onClose }: { gate: SessionGate; onClose: () => void }) {
  const { t } = useText();
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const refreshUsers = () => void queryClient.invalidateQueries({ queryKey: ["users"] });
  const invite = useMutation({
    mutationFn: () => gate.run(() => api.inviteUser(name, email)),
    onSettled: refreshUsers,
  });
  const resend = useMutation({ mutationFn: () => gate.run(() => api.forgotPassword(email)) });
  // The account exists after both results, so only the email can be sent again.
  const mailFailed = invite.error instanceof AppError && invite.error.errors.some((item) => item.code === "invite_mail_failed");
  const created = invite.isSuccess || mailFailed;
  const busy = invite.isPending || resend.isPending;
  const submit = (event: FormEvent) => { event.preventDefault(); if (!busy && !created) invite.mutate(); };
  const startOver = () => { invite.reset(); resend.reset(); };

  return <Dialog title={t.users.invite} busy={busy} onClose={onClose}>
    <form onSubmit={submit} noValidate>
      <Field id="user-name" label={t.users.name} required maxLength={100} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(t, invite.error, "name")} />
      <Field id="user-email" label={t.users.email} type="email" required maxLength={254} disabled={busy} value={email} onChange={(event) => { setEmail(event.target.value); startOver(); }} error={fieldError(t, invite.error, "email")} />
      {mailFailed && !resend.isSuccess && <Notice>{t.users.mailFailed}</Notice>}
      {!mailFailed && <FormNotice error={invite.error} />}
      {(invite.isSuccess || resend.isSuccess) && <Notice tone="info">{t.users.requested}</Notice>}
      <FormNotice error={resend.error} />
      <div className="dialog-actions">
        <button className="button" type="button" disabled={busy} onClick={onClose}>{created ? t.common.close : t.common.cancel}</button>
        {created
          ? <button className="button" type="button" disabled={busy} onClick={() => resend.mutate()}>{resend.isPending ? t.users.sending : t.users.resend}</button>
          : <button className="button button--primary" type="submit" disabled={busy}>{invite.isPending ? t.users.inviting : t.users.sendInvite}</button>}
      </div>
    </form>
  </Dialog>;
}
