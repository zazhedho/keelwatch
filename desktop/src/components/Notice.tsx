import type { ReactNode } from "react";

export function Notice({ children, tone = "error" }: { children: ReactNode; tone?: "error" | "info" }) {
  return <p className={`notice notice--${tone}`} role={tone === "error" ? "alert" : "status"}>{children}</p>;
}
