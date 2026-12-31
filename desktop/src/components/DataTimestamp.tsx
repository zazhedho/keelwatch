import { Notice } from "./Notice";
import { formatClock } from "../lib/format";

export function DataTimestamp({ updatedAt }: { updatedAt: number }) {
  return <Notice tone="info">Data terakhir pukul {formatClock(updatedAt)}. Server tidak bisa dihubungi.</Notice>;
}
