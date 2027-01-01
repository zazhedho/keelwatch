import { useEffect, useRef, useState } from "react";
import { QueryClientProvider, useQuery, useQueryClient } from "@tanstack/react-query";

import { AppShell, type Page } from "./components/AppShell";
import { DataTimestamp } from "./components/DataTimestamp";
import { Notice } from "./components/Notice";
import { Login } from "./pages/Login";
import { Machine, MachineFormDialog } from "./pages/Machine";
import { Monitor, MonitorFormDialog } from "./pages/Monitor";
import { Overview } from "./pages/Overview";
import { Settings } from "./pages/Settings";
import { api, AppError } from "./lib/api";
import { isLanguage, LanguageProvider, useText, type Language, type Text } from "./lib/i18n";
import { createQueryClient, getData, sendData, SessionGate } from "./lib/queries";
import type { Machine as MachineRecord, Monitor as MonitorRecord, Profile, Settings as SettingsRecord } from "./lib/types";

export function App() {
  const [gate] = useState(() => new SessionGate());
  const [queryClient] = useState(() => createQueryClient(gate));
  return <LanguageProvider><QueryClientProvider client={queryClient}><AppContent gate={gate} /></QueryClientProvider></LanguageProvider>;
}

function AppContent({ gate }: { gate: SessionGate }) {
  const { t, setLanguage } = useText();
  const [loginLanguage, setLoginLanguage] = useState<Language | null>(null);
  const queryClient = useQueryClient();
  const [forcedOut, setForcedOut] = useState(false);
  const [signedInAfterLogin, setSignedInAfterLogin] = useState(false);
  const [sessionRecoveryOpen, setSessionRecoveryOpen] = useState(false);
  const session = useQuery({
    queryKey: ["session"],
    queryFn: () => gate.run(() => api.sessionState()),
    staleTime: Infinity,
    refetchInterval: false,
  });

  useEffect(() => {
    gate.setSignedOutHandler(() => {
      void queryClient.cancelQueries();
      queryClient.clear();
      setSignedInAfterLogin(false);
      setForcedOut(true);
      setLoginLanguage(null);
    });
  }, [gate, queryClient]);

  const authenticated = () => {
    gate.authenticate();
    queryClient.clear();
    setSignedInAfterLogin(true);
    setSessionRecoveryOpen(false);
    setForcedOut(false);
  };
  const unreadableSession = session.error instanceof AppError && session.error.kind === "internal" && !session.data;
  if (!forcedOut && !signedInAfterLogin && unreadableSession && !sessionRecoveryOpen) {
    return <main className="startup error-page"><h1 tabIndex={-1}>{t.startup.unreadable}</h1><button className="button" type="button" onClick={() => void session.refetch()}>{t.common.retry}</button><button className="text-button" type="button" onClick={() => setSessionRecoveryOpen(true)}>{t.login.submit}</button></main>;
  }
  if (forcedOut || (!signedInAfterLogin && (session.data === "signed_out" || (session.error && !session.data)))) {
    return <Login gate={gate} onAuthenticated={authenticated} onLanguage={(language) => { setLanguage(language); setLoginLanguage(language); }} startupOffline={!!session.error && session.error instanceof Error && "kind" in session.error && session.error.kind === "offline"} />;
  }
  if (!signedInAfterLogin && (session.isPending || session.data !== "signed_in")) return <main className="startup"><p>{t.startup.session}</p></main>;
  return <AuthenticatedApp gate={gate} loginLanguage={loginLanguage} />;
}

function AuthenticatedApp({ gate, loginLanguage }: { gate: SessionGate; loginLanguage: Language | null }) {
  const { t, setLanguage } = useText();
  // A language picked on the login page is saved to the account instead of being replaced by it.
  const unsavedLanguage = useRef(loginLanguage);
  const settings = useQuery({
    queryKey: ["settings"],
    queryFn: async () => {
      if (!unsavedLanguage.current) return getData<SettingsRecord>(gate, "/api/settings");
      const saved = await sendData<SettingsRecord>(gate, "PUT", "/api/settings", { language: unsavedLanguage.current });
      unsavedLanguage.current = null;
      return saved;
    },
  });
  useEffect(() => {
    if (isLanguage(settings.data?.language)) setLanguage(settings.data.language);
  }, [settings.data?.language, setLanguage]);
  const queryClient = useQueryClient();
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => getData<Profile>(gate, "/api/auth/me") });
  const [page, setPage] = useState<Page>({ name: "overview" });
  const [addingMachine, setAddingMachine] = useState(false);
  const [addingMonitorTo, setAddingMonitorTo] = useState<string | null>(null);
  const [notice, setNotice] = useState<keyof Text["notices"] | null>(null);
  const current = profile.data;
  useEffect(() => {
    document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
  }, [page]);

  if (profile.isPending) return <main className="startup"><p>{t.startup.account}</p></main>;
  if (!current) return <main className="startup"><Notice>{profile.error instanceof Error && "kind" in profile.error && profile.error.kind === "offline" ? t.common.offline : t.startup.accountFailed}</Notice><button className="button" type="button" onClick={() => void profile.refetch()}>{t.common.retry}</button></main>;

  const content = page.name === "overview" ? (
    <Overview gate={gate} onOpenMachine={(id) => { setNotice(null); setPage({ name: "machine", id }); }} onOpenMonitor={(id) => { setNotice(null); setPage({ name: "monitor", id }); }} onAddMachine={() => { setNotice(null); setAddingMachine(true); }} onAddMonitor={setAddingMonitorTo} />
  ) : page.name === "machine" ? (
    <Machine id={page.id} gate={gate} onOpenMonitor={(id) => { setNotice(null); setPage({ name: "monitor", id }); }} onAddMonitor={setAddingMonitorTo} onBack={(reason) => { setPage({ name: "overview" }); setNotice(reason ?? null); }} />
  ) : page.name === "monitor" ? (
    <Monitor id={page.id} gate={gate} onBack={(machineId, reason) => { setPage(machineId ? { name: "machine", id: machineId } : { name: "overview" }); setNotice(reason ?? null); }} />
  ) : (
    <Settings gate={gate} profile={current} />
  );

  return <>
    <AppShell page={page} onNavigate={(target) => { setNotice(null); setPage(target); }}>
      {notice && <Notice tone="info">{t.notices[notice]}</Notice>}
      {profile.error && profile.dataUpdatedAt > 0 && <DataTimestamp updatedAt={profile.dataUpdatedAt} error={profile.error} />}
      {content}
    </AppShell>
    {addingMachine && <MachineFormDialog gate={gate} initial={null} onClose={() => setAddingMachine(false)} onSaved={(machine: MachineRecord) => {
      setAddingMachine(false);
      setNotice(null);
      setPage({ name: "machine", id: machine.id });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
    {addingMonitorTo && <MonitorFormDialog gate={gate} machineId={addingMonitorTo} initial={null} onClose={() => setAddingMonitorTo(null)} onSaved={(monitor: MonitorRecord) => {
      setAddingMonitorTo(null);
      setNotice(null);
      setPage({ name: "monitor", id: monitor.id });
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
  </>;
}
