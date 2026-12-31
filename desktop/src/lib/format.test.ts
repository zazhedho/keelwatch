import { describe, expect, it } from "vitest";

import { formatClock, formatDateTime, formatDuration, formatUptime } from "./format";

describe("formatUptime", () => {
  it("shows missing values and cuts percentages to two decimals", () => {
    expect(formatUptime(null)).toBe("belum ada data");
    expect(formatUptime(100)).toBe("100%");
    expect(formatUptime(99.999)).toBe("99,99%");
  });
});

describe("formatDuration", () => {
  it("uses Indonesian duration units", () => {
    expect(formatDuration(72 * 60)).toBe("1 jam 12 menit");
    expect(formatDuration(30)).toBe("kurang dari 1 menit");
  });
});

it("formats UTC timestamps in the computer's local time zone", () => {
  const timestamp = "2026-12-31T03:04:00Z";
  expect(formatDateTime(timestamp)).toBe(new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "short" }).format(new Date(timestamp)));
  expect(formatClock(new Date(timestamp).valueOf())).toBe(new Intl.DateTimeFormat("id-ID", { hour: "2-digit", minute: "2-digit" }).format(new Date(timestamp)));
});
