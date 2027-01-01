import { useEffect } from "react";

import { useText } from "../lib/i18n";
import { can } from "../lib/permissions";
import type { SessionGate } from "../lib/queries";
import type { Profile } from "../lib/types";
import { Account } from "./Account";
import { Users } from "./Users";
import { Link } from "../components/Link";
import type { Page } from "../lib/route";

export function Settings({ gate, profile, page, onNavigate }: { gate: SessionGate; profile: Profile; page: Extract<Page, { name: "settings" }>; onNavigate: (page: Page, options?: { replace?: boolean }) => void }) {
  const { t } = useText();
  const canSeeUsers = can(profile, "users:list") || can(profile, "users:create");
  const current = canSeeUsers ? page.tab : "account";
  useEffect(() => {
    if (!canSeeUsers && page.tab === "users") onNavigate({ name: "settings", tab: "account" }, { replace: true });
  }, [canSeeUsers, page.tab, onNavigate]);
  return (
    <section className="page">
      <div className="band">
        <header className="page-heading"><h1 tabIndex={-1}>{t.settings.title}</h1></header>
        {canSeeUsers && <nav className="tabs" aria-label={t.settings.title}>
          {(["account", "users"] as const).map((name) => {
            const target: Page = { name: "settings", tab: name };
            return <Link key={name} to={target} aria-current={current === name ? "page" : undefined} onClick={() => onNavigate(target)}>{t.settings[name]}</Link>;
          })}
        </nav>}
      </div>
      {current === "users" ? <Users gate={gate} profile={profile} /> : <Account gate={gate} profile={profile} />}
    </section>
  );
}
