import { useEffect, useState } from "react";

import { AppError } from "../lib/api";
import { formatClock, formatDateTime, formatElapsed } from "../lib/format";
import { Notice } from "./Notice";

export function DataTimestamp({ updatedAt, error }: { updatedAt: number; error?: unknown }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  if (error) {
    const reason = error instanceof AppError && error.kind === "offline"
      ? "Server tidak bisa dihubungi."
      : error instanceof AppError && error.kind === "api" && error.status === 429
        ? "Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi."
        : "Data tidak dapat diperbarui.";
    const updated = new Date(updatedAt);
    const timestamp = updated.toDateString() === new Date(now).toDateString()
      ? `pukul ${formatClock(updatedAt)}`
      : formatDateTime(updated.toISOString());
    return <Notice tone="info">Data terakhir {timestamp}. {reason}</Notice>;
  }
  return <p className="updated-at">Diperbarui {formatElapsed(updatedAt, now)} lalu</p>;
}
