import type { ReactNode } from "react";

export type Page =
  | { name: "overview" }
  | { name: "machine"; id: string }
  | { name: "monitor"; id: string }
  | { name: "users" }
  | { name: "account" };

export function AppShell({
  page,
  canSeeUsers,
  userName,
  onNavigate,
  onAddMachine,
  children,
}: {
  page: Page;
  canSeeUsers: boolean;
  userName: string;
  onNavigate: (page: Page) => void;
  onAddMachine: () => void;
  children: ReactNode;
}) {
  const navItem = (name: string, target: Page) => (
    <button type="button" aria-current={page.name === target.name ? "page" : undefined} onClick={() => onNavigate(target)}>{name}</button>
  );
  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">Keelwatch</div>
        <nav aria-label="Menu utama">
          {navItem("Ringkasan", { name: "overview" })}
          {canSeeUsers && navItem("Pengguna", { name: "users" })}
          {navItem("Akun", { name: "account" })}
        </nav>
        <div className="sidebar-bottom">
          <button className="button button--primary" type="button" onClick={onAddMachine}>Tambah server</button>
          <p className="sidebar-user">{userName}</p>
        </div>
      </aside>
      <main className="main-content">{children}</main>
    </div>
  );
}
