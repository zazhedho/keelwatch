import { useEffect, useState } from "react";

import { AppError } from "../lib/api";
import { formatClock, formatElapsed } from "../lib/format";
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
    return <Notice tone="info">Data terakhir pukul {formatClock(updatedAt)}. {reason}</Notice>;
  }
  return <p className="updated-at">Diperbarui {formatElapsed(updatedAt, now)} lalu</p>;
}
