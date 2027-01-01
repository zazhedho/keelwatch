import { useEffect, useRef, useState } from "react";
import { QueryClientProvider, useQuery, useQueryClient } from "@tanstack/react-query";

import { AppShell } from "./components/AppShell";
import { DataTimestamp } from "./components/DataTimestamp";
import { Notice } from "./components/Notice";
import { Login } from "./pages/Login";
import { Machine, MachineFormDialog } from "./pages/Machine";
import { Monitor, MonitorFormDialog } from "./pages/Monitor";
import { Overview } from "./pages/Overview";
import { Settings } from "./pages/Settings";
import { api, AppError } from "./lib/api";
import { isLanguage, LanguageProvider, pickedLanguage, useText, type Text } from "./lib/i18n";
import { createQueryClient, getData, languageSave, SessionGate } from "./lib/queries";
import { usePage, type Page } from "./lib/route";
import type { Machine as MachineRecord, Monitor as MonitorRecord, Profile, Settings as SettingsRecord } from "./lib/types";

export function App() {
  const [gate] = useState(() => new SessionGate());
  const [queryClient] = useState(() => createQueryClient(gate));
  return <LanguageProvider><QueryClientProvider client={queryClient}><AppContent gate={gate} /></QueryClientProvider></LanguageProvider>;
}

function AppContent({ gate }: { gate: SessionGate }) {
  const { t, setLanguage } = useText();
  const queryClient = useQueryClient();
  const [page, setPage] = usePage();
  const [forcedOut, setForcedOut] = useState(false);
  const [signedInAfterLogin, setSignedInAfterLogin] = useState(false);
  const [sessionRecoveryOpen, setSessionRecoveryOpen] = useState(false);
  const session = useQuery({
    queryKey: ["session"],
    queryFn: () => gate.run(() => api.sessionState()),
    refetchInterval: 30_000,
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: true,
  });
  useEffect(() => {
    if (forcedOut || session.isPending || (!signedInAfterLogin && session.data !== "signed_in")) document.title = "Keelwatch";
  }, [forcedOut, session.data, session.isPending, signedInAfterLogin]);

  useEffect(() => {
    gate.setSignedOutHandler(() => {
      void queryClient.cancelQueries();
      queryClient.clear();
      setSignedInAfterLogin(false);
      setForcedOut(true);
      pickedLanguage.clear();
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
    return <Login gate={gate} onAuthenticated={authenticated} onLanguage={(language) => { setLanguage(language); pickedLanguage.set(language); }} startupOffline={!!session.error && session.error instanceof Error && "kind" in session.error && session.error.kind === "offline"} />;
  }
  if (!signedInAfterLogin && (session.isPending || session.data !== "signed_in")) return <main className="startup"><p>{t.startup.session}</p></main>;
  return <AuthenticatedApp gate={gate} page={page} setPage={setPage} />;
}

function AuthenticatedApp({ gate, page, setPage }: { gate: SessionGate; page: Page; setPage: (page: Page, options?: { replace?: boolean }) => void }) {
  const { t, setLanguage } = useText();
  const queryClient = useQueryClient();
  const settings = useQuery({
    queryKey: ["settings"],
    queryFn: async () => {
      const picked = pickedLanguage.get();
      if (!picked) return getData<SettingsRecord>(gate, "/api/settings");
      const saved = await queryClient.getMutationCache().build(queryClient, languageSave(gate)).execute(picked);
      pickedLanguage.clear();
      return saved;
    },
  });
  useEffect(() => {
    if (isLanguage(settings.data?.language)) setLanguage(settings.data.language);
  }, [settings.data?.language, setLanguage]);
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => getData<Profile>(gate, "/api/auth/me") });
  const [addingMachine, setAddingMachine] = useState(false);
  const [addingMonitorTo, setAddingMonitorTo] = useState<string | null>(null);
  const [notice, setNotice] = useState<keyof Text["notices"] | null>(null);
  const current = profile.data;
  const profileId = useRef<string | undefined>(undefined);
  const changedProfile = !!current && profileId.current !== undefined && profileId.current !== current.id;
  useEffect(() => {
    if (!current) return;
    if (profileId.current !== undefined && profileId.current !== current.id) {
      queryClient.clear();
      setPage({ name: "overview" }, { replace: true });
      setNotice(null);
    }
    profileId.current = current.id;
  }, [current?.id, queryClient, setPage]);
  const setPageWithNotice = (next: Page, options?: { replace?: boolean }) => { setNotice(null); setPage(next, options); };
  useEffect(() => {
    document.querySelector<HTMLElement>(".main-content h1[tabindex='-1']")?.focus();
  }, [page, current?.id]);
  useEffect(() => {
    if (!current) { document.title = "Keelwatch"; return; }
    if (page.name === "machine" || page.name === "monitor") return;
    const title = page.name === "overview" ? `${t.nav.overview} · Keelwatch`
      : page.tab === "users" ? `${t.settings.users} · ${t.settings.title}` : `${t.settings.title} · Keelwatch`;
    document.title = title;
  }, [current?.id, page, t]);
  useEffect(() => {
    setAddingMachine(false);
    setAddingMonitorTo(null);
  }, [page]);
  useEffect(() => {
    const clearNotice = () => setNotice(null);
    window.addEventListener("popstate", clearNotice);
    window.addEventListener("keelwatch:navigate", clearNotice);
    return () => {
      window.removeEventListener("popstate", clearNotice);
      window.removeEventListener("keelwatch:navigate", clearNotice);
    };
  }, []);

  if (profile.isPending) return <main className="startup"><p>{t.startup.account}</p></main>;
  if (changedProfile) return <main className="startup"><p>{t.startup.account}</p></main>;
  if (!current) return <main className="startup"><Notice>{profile.error instanceof Error && "kind" in profile.error && profile.error.kind === "offline" ? t.common.offline : t.startup.accountFailed}</Notice><button className="button" type="button" onClick={() => void profile.refetch()}>{t.common.retry}</button></main>;

  const content = page.name === "overview" ? (
    <Overview gate={gate} onOpenMachine={() => setNotice(null)} onOpenMonitor={() => setNotice(null)} onAddMachine={() => { setNotice(null); setAddingMachine(true); }} onAddMonitor={setAddingMonitorTo} />
  ) : page.name === "machine" ? (
    <Machine id={page.id} gate={gate} onOpenMonitor={() => setNotice(null)} onAddMonitor={setAddingMonitorTo} onBack={(reason, replace) => { setPageWithNotice({ name: "overview" }, { replace }); setNotice(reason ?? null); }} />
  ) : page.name === "monitor" ? (
    <Monitor id={page.id} gate={gate} onBack={(machineId, reason, replace) => { setPageWithNotice(machineId ? { name: "machine", id: machineId } : { name: "overview" }, { replace: replace ?? !!reason }); setNotice(reason ?? null); }} />
  ) : (
    <Settings gate={gate} profile={current} page={page} onNavigate={setPage} />
  );

  return <>
    <AppShell page={page} onNavigate={() => setNotice(null)}>
      <div className="floating-notices">
        {notice && <Notice tone="info">{t.notices[notice]}</Notice>}
        {profile.error && profile.dataUpdatedAt > 0 && <DataTimestamp updatedAt={profile.dataUpdatedAt} error={profile.error} />}
      </div>
      {content}
    </AppShell>
    {addingMachine && <MachineFormDialog gate={gate} initial={null} onClose={() => setAddingMachine(false)} onSaved={(machine: MachineRecord) => {
      setAddingMachine(false);
      setNotice(null);
      setPageWithNotice({ name: "machine", id: machine.id });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
    {addingMonitorTo && <MonitorFormDialog gate={gate} machineId={addingMonitorTo} initial={null} onClose={() => setAddingMonitorTo(null)} onSaved={(monitor: MonitorRecord) => {
      setAddingMonitorTo(null);
      setNotice(null);
      setPageWithNotice({ name: "monitor", id: monitor.id });
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
  </>;
}
