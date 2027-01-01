import { useState, type FormEvent } from "react";
import { useMutation } from "@tanstack/react-query";

import { Field } from "../components/Field";
import { Notice } from "../components/Notice";
import { api, fieldError, formError } from "../lib/api";
import { SessionGate } from "../lib/queries";

export function Login({ gate, onAuthenticated, startupOffline = false }: { gate: SessionGate; onAuthenticated: () => void; startupOffline?: boolean }) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [forgot, setForgot] = useState(false);
  const login = useMutation({
    mutationFn: () => gate.run(() => api.login(email, password)),
    onSuccess: () => {
      setPassword("");
      onAuthenticated();
    },
  });
  const reset = useMutation({
    mutationFn: () => gate.run(() => api.forgotPassword(email)),
  });
  const busy = login.isPending || reset.isPending;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (forgot) reset.mutate();
    else login.mutate();
  };
  const error = forgot ? formError(reset.error) : formError(login.error);

  return (
    <main className="login-screen">
      <section className="login-panel" aria-labelledby="login-title">
        <p className="brand">Keelwatch</p>
        <h1 id="login-title">{forgot ? "Atur password" : "Masuk"}</h1>
        {startupOffline && <Notice>Server tidak bisa dihubungi</Notice>}
        <form onSubmit={submit} noValidate>
          <Field id="login-email" label="Email" type="email" autoComplete="username" required value={email} onChange={(event) => setEmail(event.target.value)} error={fieldError(forgot ? reset.error : login.error, "email")} />
          {!forgot && <Field id="login-password" label="Password" type="password" autoComplete="current-password" required value={password} onChange={(event) => setPassword(event.target.value)} error={fieldError(login.error, "password")} />}
          {error && <Notice>{error}</Notice>}
          {reset.isSuccess && <Notice tone="info">Jika email terdaftar, tautan atur password akan dikirim.</Notice>}
          <button className="button button--primary" type="submit" disabled={busy}>{busy ? "Memeriksa…" : forgot ? "Kirim tautan" : "Masuk"}</button>
        </form>
        <button className="text-button" type="button" disabled={busy} onClick={() => { setForgot((value) => !value); login.reset(); reset.reset(); }}>
          {forgot ? "Kembali masuk" : "Lupa password"}
        </button>
      </section>
    </main>
  );
}
