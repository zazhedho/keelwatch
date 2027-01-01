import { useState, type FormEvent } from "react";
import { useMutation } from "@tanstack/react-query";

import { Field } from "../components/Field";
import { FormNotice, Notice } from "../components/Notice";
import { LanguageSwitch } from "../components/LanguageSwitch";
import { api, fieldError } from "../lib/api";
import { useText, type Language } from "../lib/i18n";
import { SessionGate } from "../lib/queries";

export function Login({ gate, onAuthenticated, onLanguage, startupOffline = false }: { gate: SessionGate; onAuthenticated: () => void; onLanguage: (language: Language) => void; startupOffline?: boolean }) {
  const { t } = useText();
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
  const error = forgot ? reset.error : login.error;

  return (
    <main className="login-screen">
      <section className="login-panel" aria-labelledby="login-title">
        <p className="brand">Keelwatch</p>
        <h1 id="login-title">{forgot ? t.login.resetTitle : t.login.title}</h1>
        {startupOffline && <Notice>{t.common.offline}</Notice>}
        <form onSubmit={submit} noValidate>
          <Field id="login-email" label={t.login.email} type="email" autoComplete="username" required value={email} onChange={(event) => setEmail(event.target.value)} error={fieldError(t, error, "email")} />
          {!forgot && <Field id="login-password" label={t.login.password} type="password" autoComplete="current-password" required value={password} onChange={(event) => setPassword(event.target.value)} error={fieldError(t, login.error, "password")} />}
          <FormNotice error={error} />
          {reset.isSuccess && <Notice tone="info">{t.login.linkSent}</Notice>}
          <button className="button button--primary" type="submit" disabled={busy}>{busy ? t.login.busy : forgot ? t.login.sendLink : t.login.submit}</button>
        </form>
        <button className="text-button" type="button" disabled={busy} onClick={() => { setForgot((value) => !value); login.reset(); reset.reset(); }}>
          {forgot ? t.login.back : t.login.forgot}
        </button>
      </section>
      <LanguageSwitch onChange={onLanguage} />
    </main>
  );
}
