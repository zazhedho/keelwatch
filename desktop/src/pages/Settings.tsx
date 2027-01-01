import { useState } from "react";

import { useText } from "../lib/i18n";
import { can } from "../lib/permissions";
import type { SessionGate } from "../lib/queries";
import type { Profile } from "../lib/types";
import { Account } from "./Account";
import { Users } from "./Users";

export function Settings({ gate, profile }: { gate: SessionGate; profile: Profile }) {
  const { t } = useText();
  const [tab, setTab] = useState<"account" | "users">("account");
  const canSeeUsers = can(profile, "users:list") || can(profile, "users:create");
  const current = canSeeUsers ? tab : "account";
  return (
    <section className="page page--narrow">
      <div className="band">
        <header className="page-heading"><h1 tabIndex={-1}>{t.settings.title}</h1></header>
        {canSeeUsers && <nav className="tabs" aria-label={t.settings.title}>
          {(["account", "users"] as const).map((name) => <button key={name} type="button" aria-current={current === name ? "page" : undefined} onClick={() => setTab(name)}>{t.settings[name]}</button>)}
        </nav>}
      </div>
      {current === "users" ? <Users gate={gate} profile={profile} /> : <Account gate={gate} profile={profile} />}
    </section>
  );
}
