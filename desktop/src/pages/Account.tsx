import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { Dialog } from "../components/Dialog";
import { DataTimestamp } from "../components/DataTimestamp";
import { Field } from "../components/Field";
import { Notice } from "../components/Notice";
import { api, fieldError, formError } from "../lib/api";
import { formatDateTime } from "../lib/format";
import { getData, SessionGate } from "../lib/queries";
import type { Profile, Session } from "../lib/types";

export function Account({ gate, profile }: { gate: SessionGate; profile: Profile }) {
  const queryClient = useQueryClient();
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: () => getData<Session[]>(gate, "/api/auth/sessions") });
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [ending, setEnding] = useState<Session | null>(null);
  const change = useMutation({
    mutationFn: () => gate.run(() => api.changePassword(currentPassword, newPassword)),
    onSuccess: () => {
      setCurrentPassword("");
      setNewPassword("");
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
    },
  });
  const signOut = useMutation({
    mutationFn: () => gate.run(() => api.logout()),
    onSuccess: () => gate.expire(),
  });
  const endSession = useMutation({
    mutationFn: (session: Session) => gate.run(async () => {
      await api.request("DELETE", `/api/auth/sessions/${session.id}`);
      if (session.current) await api.logout();
      return session.current;
    }),
    onSuccess: (current) => {
      if (current) gate.expire();
      else void queryClient.invalidateQueries({ queryKey: ["sessions"] });
      setEnding(null);
    },
  });
  const endOthers = useMutation({
    mutationFn: () => gate.run(async () => { await api.request("DELETE", "/api/auth/sessions"); }),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: ["sessions"] }),
  });
  const submit = (event: FormEvent) => { event.preventDefault(); if (!change.isPending) change.mutate(); };

  return (
    <section className="page account-page">
      <header className="page-heading"><h1 tabIndex={-1}>Akun</h1><p>{profile.name} · {profile.email}</p></header>
      <section className="form-section" aria-labelledby="password-title">
        <h2 id="password-title">Ganti password</h2>
        <form className="compact-form" onSubmit={submit} noValidate>
          <Field id="current-password" label="Password saat ini" type="password" autoComplete="current-password" required value={currentPassword} onChange={(event) => setCurrentPassword(event.target.value)} error={fieldError(change.error, "current_password")} />
          <Field id="new-password" label="Password baru" type="password" autoComplete="new-password" required value={newPassword} onChange={(event) => setNewPassword(event.target.value)} hint="Gunakan 8–64 karakter. Tambahkan sedikitnya satu huruf kecil (a–z), satu huruf besar (A–Z), satu angka (0–9), dan satu simbol. Jangan gunakan nama lengkap, bagian nama yang terdiri dari 3 karakter atau lebih, atau bagian alamat email sebelum @ yang terdiri dari 3 karakter atau lebih. Hindari tiga huruf atau angka naik atau turun berurutan, serta tiga angka sama berturut-turut. Password baru harus berbeda dari password saat ini." error={fieldError(change.error, "new_password")} />
          {formError(change.error) && <Notice>{formError(change.error) ?? "Password tidak dapat diganti."}</Notice>}
          <button className="button button--primary" type="submit" disabled={change.isPending}>{change.isPending ? "Menyimpan…" : "Simpan password"}</button>
        </form>
      </section>
      <section className="detail-section" aria-labelledby="sessions-title">
        <div className="section-heading"><h2 id="sessions-title">Sesi masuk</h2><button className="button button--small" type="button" disabled={endOthers.isPending || !sessions.data?.some((session) => !session.current)} onClick={() => { if (!endOthers.isPending) endOthers.mutate(); }}>{endOthers.isPending ? "Mengakhiri…" : "Akhiri sesi lain"}</button></div>
        {sessions.isPending && <p className="loading-line">Memuat sesi…</p>}
        {sessions.isError && !sessions.data && <><Notice>{formError(sessions.error) ?? "Sesi tidak bisa dimuat."}</Notice><button className="button" type="button" onClick={() => void sessions.refetch()}>Coba lagi</button></>}
        {sessions.error && sessions.data && <DataTimestamp updatedAt={sessions.dataUpdatedAt} error={sessions.error} />}
        {sessions.data?.length === 0 && <p className="empty-inline">Tidak ada sesi aktif.</p>}
        {sessions.data && <div className="session-list">{sessions.data.map((session) => <article className="session-row" key={session.id}>
          <div><h3>{session.current ? "Perangkat ini" : session.user_agent || "Perangkat lain"}</h3><p>{session.ip}</p><p className="user-meta">Masuk {formatDateTime(session.login_at)} · Aktif {formatDateTime(session.last_activity)}</p></div>
          <button className="button button--small" type="button" onClick={() => setEnding(session)}>Akhiri sesi</button>
        </article>)}</div>}
      </section>
      {signOut.error && <Notice>{formError(signOut.error) ?? "Keluar gagal."}</Notice>}
      <button className="button" type="button" disabled={signOut.isPending} onClick={() => { if (!signOut.isPending) signOut.mutate(); }}>{signOut.isPending ? "Keluar…" : "Keluar"}</button>
      {ending && <Dialog title="Akhiri sesi" busy={endSession.isPending} onClose={() => { if (!endSession.isPending) setEnding(null); }}>
        <p>{ending.current ? "Sesi ini akan berakhir dan Anda kembali ke halaman masuk." : `Sesi ${ending.user_agent || ending.ip} akan berakhir.`}</p>
        {endSession.error && <Notice>{formError(endSession.error) ?? "Sesi tidak dapat diakhiri."}</Notice>}
        <div className="dialog-actions"><button className="button" type="button" disabled={endSession.isPending} onClick={() => setEnding(null)}>Batal</button><button className="button button--danger" type="button" disabled={endSession.isPending} onClick={() => { if (!endSession.isPending) endSession.mutate(ending); }}>{endSession.isPending ? "Mengakhiri…" : "Akhiri sesi"}</button></div>
      </Dialog>}
    </section>
  );
}
