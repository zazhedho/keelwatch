import { useEffect, useState } from "react";

import { AppError } from "../lib/api";
import { useText } from "../lib/i18n";
import { Notice } from "./Notice";

export function DataTimestamp({ updatedAt, error }: { updatedAt: number; error?: unknown }) {
  const { t, format } = useText();
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  if (error) {
    const reason = error instanceof AppError && error.kind === "offline"
      ? `${t.common.offline}.`
      : error instanceof AppError && error.kind === "api" && error.status === 429
        ? t.codes.too_many_requests
        : t.updated.failed;
    return <Notice tone="info">{t.updated.stale(format.moment(new Date(updatedAt).toISOString(), now), format.isToday(updatedAt, now), reason ?? "")}</Notice>;
  }
  return <p className="updated-at">{t.updated.ago(format.elapsed(updatedAt, now))}</p>;
}
