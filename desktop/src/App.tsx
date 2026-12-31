import { useEffect, useState } from "react";
import { QueryClientProvider, useQuery, useQueryClient } from "@tanstack/react-query";

import { AppShell, type Page } from "./components/AppShell";
import { DataTimestamp } from "./components/DataTimestamp";
import { Notice } from "./components/Notice";
import { Account } from "./pages/Account";
import { Login } from "./pages/Login";
import { Machine, MachineFormDialog } from "./pages/Machine";
import { Monitor, MonitorFormDialog } from "./pages/Monitor";
import { Overview } from "./pages/Overview";
import { Users } from "./pages/Users";
import { api, AppError } from "./lib/api";
import { createQueryClient, getData, SessionGate } from "./lib/queries";
import type { Machine as MachineRecord, Monitor as MonitorRecord, Profile } from "./lib/types";

export function App() {
  const [gate] = useState(() => new SessionGate());
  const [queryClient] = useState(() => createQueryClient(gate));
  return <QueryClientProvider client={queryClient}><AppContent gate={gate} /></QueryClientProvider>;
}

function AppContent({ gate }: { gate: SessionGate }) {
  const queryClient = useQueryClient();
  const [forcedOut, setForcedOut] = useState(false);
  const [signedInAfterLogin, setSignedInAfterLogin] = useState(false);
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
    });
  }, [gate, queryClient]);

  const authenticated = () => {
    gate.authenticate();
    queryClient.clear();
    setSignedInAfterLogin(true);
    setForcedOut(false);
  };
  if (forcedOut || (!signedInAfterLogin && (session.data === "signed_out" || (session.error && !session.data)))) {
    return <Login gate={gate} onAuthenticated={authenticated} startupOffline={!!session.error && session.error instanceof Error && "kind" in session.error && session.error.kind === "offline"} />;
  }
  if (!signedInAfterLogin && (session.isPending || session.data !== "signed_in")) return <main className="startup"><p>Memuat sesi…</p></main>;
  return <AuthenticatedApp gate={gate} />;
}

function AuthenticatedApp({ gate }: { gate: SessionGate }) {
  const queryClient = useQueryClient();
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => getData<Profile>(gate, "/api/auth/me") });
  const [page, setPage] = useState<Page>({ name: "overview" });
  const [addingMachine, setAddingMachine] = useState(false);
  const [addingMonitorTo, setAddingMonitorTo] = useState<string | null>(null);
  const current = profile.data;
  const canSeeUsers = current?.permissions.some((permission) => permission === "users:list" || permission === "users:create") ?? false;

  useEffect(() => {
    if (page.name === "users" && !canSeeUsers) setPage({ name: "overview" });
  }, [page.name, canSeeUsers]);

  if (profile.isPending) return <main className="startup"><p>Memuat akun…</p></main>;
  if (!current) return <main className="startup"><Notice>{profile.error instanceof Error && "kind" in profile.error && profile.error.kind === "offline" ? "Server tidak bisa dihubungi" : "Akun tidak dapat dimuat."}</Notice><button className="button" type="button" onClick={() => void profile.refetch()}>Coba lagi</button></main>;

  const onAddMachine = () => setAddingMachine(true);
  const content = page.name === "overview" ? (
    <Overview gate={gate} onOpenMachine={(id) => setPage({ name: "machine", id })} onOpenMonitor={(id) => setPage({ name: "monitor", id })} onAddMonitor={setAddingMonitorTo} />
  ) : page.name === "machine" ? (
    <Machine id={page.id} gate={gate} onOpenMonitor={(id) => setPage({ name: "monitor", id })} onAddMonitor={setAddingMonitorTo} onBack={() => setPage({ name: "overview" })} />
  ) : page.name === "monitor" ? (
    <Monitor id={page.id} gate={gate} onBack={(machineId) => setPage(machineId ? { name: "machine", id: machineId } : { name: "overview" })} />
  ) : page.name === "users" ? (
    <Users gate={gate} profile={current} />
  ) : (
    <Account gate={gate} profile={current} />
  );

  return <>
    <AppShell page={page} canSeeUsers={canSeeUsers} userName={current.name} onNavigate={(target) => { if (target.name !== "users" || canSeeUsers) setPage(target); }} onAddMachine={onAddMachine}>
      {profile.error instanceof AppError && profile.error.kind === "offline" && profile.dataUpdatedAt > 0 && <DataTimestamp updatedAt={profile.dataUpdatedAt} />}
      {content}
    </AppShell>
    {addingMachine && <MachineFormDialog gate={gate} initial={null} onClose={() => setAddingMachine(false)} onSaved={(machine: MachineRecord) => {
      setAddingMachine(false);
      setPage({ name: "machine", id: machine.id });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
    {addingMonitorTo && <MonitorFormDialog gate={gate} machineId={addingMonitorTo} initial={null} onClose={() => setAddingMonitorTo(null)} onSaved={(monitor: MonitorRecord) => {
      setAddingMonitorTo(null);
      setPage({ name: "monitor", id: monitor.id });
      void queryClient.invalidateQueries({ queryKey: ["monitors"] });
      void queryClient.invalidateQueries({ queryKey: ["machines"] });
    }} />}
  </>;
}
