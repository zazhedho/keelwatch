import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Field } from "../components/Field";
import { DataTimestamp } from "../components/DataTimestamp";
import { Notice } from "../components/Notice";
import { api, AppError, fieldError, formError } from "../lib/api";
import { formatDateTime } from "../lib/format";
import { getAll, SessionGate } from "../lib/queries";
import type { Profile, User } from "../lib/types";

export function Users({ gate, profile }: { gate: SessionGate; profile: Profile }) {
  const queryClient = useQueryClient();
  const canList = profile.permissions.includes("users:list");
  const canInvite = profile.permissions.includes("users:create");
  const users = useQuery({ queryKey: ["users"], queryFn: () => getAll<User>(gate, "/api/users"), enabled: canList });
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [invitedEmail, setInvitedEmail] = useState("");
  const invite = useMutation({
    mutationFn: () => gate.run(() => api.inviteUser(name, email)),
    onSuccess: () => {
      setName("");
      setInvitedEmail(email);
      void queryClient.invalidateQueries({ queryKey: ["users"] });
    },
    onError: (error) => {
      if (error instanceof AppError && error.errors.some((item) => item.code === "invite_mail_failed")) setInvitedEmail(email);
    },
  });
  const resend = useMutation({
    mutationFn: (targetEmail: string) => gate.run(() => api.forgotPassword(targetEmail)),
    onSuccess: (_data, targetEmail) => setInvitedEmail(targetEmail),
  });
  const submit = (event: FormEvent) => { event.preventDefault(); invite.mutate(); };
  const inviteFailed = invite.error instanceof AppError && invite.error.errors.some((item) => item.code === "invite_mail_failed");

  return (
    <section className="page users-page">
      <header className="page-heading"><h1>Pengguna</h1></header>
      {canInvite && <section className="form-section" aria-labelledby="invite-title">
        <h2 id="invite-title">Undang pengguna</h2>
        <form className="compact-form" onSubmit={submit} noValidate>
          <Field id="user-name" label="Nama pengguna" required maxLength={100} value={name} onChange={(event) => setName(event.target.value)} error={fieldError(invite.error, "name")} />
          <Field id="user-email" label="Email pengguna" type="email" required maxLength={254} value={email} onChange={(event) => setEmail(event.target.value)} error={fieldError(invite.error, "email")} />
          {!inviteFailed && formError(invite.error) && <Notice>{formError(invite.error) ?? "Undangan gagal."}</Notice>}
          {inviteFailed && <Notice>Akun sudah ada. Email undangan belum diminta.</Notice>}
          {invite.isSuccess && <Notice tone="info">Email undangan diminta</Notice>}
          <div className="action-row">
            {!inviteFailed && <button className="button button--primary" type="submit" disabled={invite.isPending || !canInvite}>{invite.isPending ? "Meminta undangan…" : "Undang pengguna"}</button>}
            {invitedEmail && <button className="button" type="button" disabled={resend.isPending} onClick={() => { invite.reset(); resend.mutate(invitedEmail); }}>{resend.isPending ? "Mengirim…" : "Kirim ulang"}</button>}
          </div>
          {resend.isSuccess && <Notice tone="info">Email undangan diminta</Notice>}
          {formError(resend.error) && <Notice>{formError(resend.error) ?? "Email tidak dapat diminta."}</Notice>}
        </form>
      </section>}
      {canList ? (
        <section className="detail-section" aria-labelledby="users-list-title">
          <h2 id="users-list-title">Daftar pengguna</h2>
          {users.isPending && <p className="loading-line">Memuat pengguna…</p>}
          {users.isError && !users.data && <><Notice>{formError(users.error) ?? "Pengguna tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => void users.refetch()}>Coba lagi</button></>}
          {users.error instanceof AppError && users.error.kind === "offline" && users.data && <DataTimestamp updatedAt={users.dataUpdatedAt} />}
          {users.data?.length === 0 && <p className="empty-inline">Belum ada pengguna.</p>}
          {users.data && users.data.length > 0 && <div className="user-list">{users.data.map((user) => <article className="user-row" key={user.id}>
            <div><h3>{user.name}</h3><p>{user.email}</p><p className="user-meta">{user.role.display_name} · {formatDateTime(user.created_at)}</p></div>
            {canInvite && <button className="button button--small" type="button" disabled={resend.isPending} onClick={() => resend.mutate(user.email)}>Kirim ulang</button>}
          </article>)}</div>}
        </section>
      ) : !canInvite ? <Notice>Anda tidak punya akses ke pengguna.</Notice> : null}
    </section>
  );
}
