import type { ReactNode } from "react";

import { formError } from "../lib/api";
import { useText } from "../lib/i18n";

export function Notice({ children, tone = "error" }: { children: ReactNode; tone?: "error" | "info" }) {
  return <p className={`notice notice--${tone}`} role={tone === "error" ? "alert" : "status"}>{children}</p>;
}

// Errors shown beside a field are left out here.
export function FormNotice({ error }: { error: unknown }) {
  const { t } = useText();
  const message = formError(t, error);
  return message ? <Notice>{message}</Notice> : null;
}
