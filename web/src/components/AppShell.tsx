import type { ReactNode } from "react";

import { useText } from "../lib/i18n";
import { Link } from "./Link";
import type { Page } from "../lib/route";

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
              const target: Page = name === "settings" ? { name: "settings", tab: "account" } : { name: "overview" };
              return <Link key={name} to={target} className={active ? "active" : undefined} aria-current={page.name === name ? "page" : undefined} onClick={() => onNavigate(target)}>{t.nav[name]}</Link>;
            })}
          </nav>
        </div>
      </header>
      <main className="main-content">{children}</main>
    </div>
  );
}
