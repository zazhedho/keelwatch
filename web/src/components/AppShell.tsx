import type { ReactNode } from "react";

import { useText } from "../lib/i18n";

export type Page =
  | { name: "overview" }
  | { name: "machine"; id: string }
  | { name: "monitor"; id: string }
  | { name: "settings" };

export function AppShell({ page, onNavigate, children }: { page: Page; onNavigate: (page: Page) => void; children: ReactNode }) {
  const { t } = useText();
  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-inner">
          <div className="brand">Keelwatch</div>
          <nav aria-label={t.nav.label}>
            {(["overview", "settings"] as const).map((name) => {
              const active = (name === "settings") === (page.name === "settings");
              return <button key={name} type="button" className={active ? "active" : undefined} aria-current={page.name === name ? "page" : undefined} onClick={() => onNavigate({ name })}>{t.nav[name]}</button>;
            })}
          </nav>
        </div>
      </header>
      <main className="main-content">{children}</main>
    </div>
  );
}
