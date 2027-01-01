import { describe, expect, it } from "vitest";

import { createFormat } from "./format";
import { en } from "./i18n/en";
import { id } from "./i18n/id";

const english = createFormat(en);
const indonesian = createFormat(id);

describe("uptime", () => {
  it("shows missing values and cuts percentages to two decimals", () => {
    expect(english.uptime(null)).toBe("no data yet");
    expect(indonesian.uptime(null)).toBe("belum ada data");
    expect(english.uptime(1.15)).toBe("1.15%");
    expect(indonesian.uptime(1.15)).toBe("1,15%");
    expect(indonesian.uptime(100)).toBe("100%");
    expect(indonesian.uptime(99.999)).toBe("99,99%");
  });
});

describe("durations", () => {
  it("uses the units of the language and English plurals", () => {
    expect(indonesian.duration(72 * 60)).toBe("1 jam 12 menit");
    expect(english.duration(72 * 60)).toBe("1 hour 12 minutes");
    expect(english.duration(25 * 3600)).toBe("1 day 1 hour");
    expect(indonesian.duration(30)).toBe("kurang dari 1 menit");
    expect(english.duration(30)).toBe("less than a minute");
  });

  it("shortens to the largest unit for table rows", () => {
    expect(english.shortDuration(30)).toBe("<1 min");
    expect(english.shortDuration(23 * 60)).toBe("23 min");
    expect(indonesian.shortDuration(23 * 60)).toBe("23 mnt");
    expect(english.shortDuration(50 * 3600)).toBe("2 d");
  });

  it("formats update ages", () => {
    expect(indonesian.elapsed(10_000, 20_000)).toBe("10 detik");
    expect(english.elapsed(0, 60_000)).toBe("1 minute");
  });
});

it("formats UTC timestamps in the computer's local time zone", () => {
  const timestamp = "2026-12-31T03:04:00Z";
  for (const [format, locale] of [[english, "en-GB"], [indonesian, "id-ID"]] as const) {
    expect(format.dateTime(timestamp)).toBe(new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(new Date(timestamp)));
    expect(format.clock(Date.parse(timestamp))).toBe(new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(new Date(timestamp)));
  }
});

it("names only the time for a moment today and the date otherwise", () => {
  const now = new Date(2027, 0, 2, 8).valueOf();
  expect(english.moment(new Date(2027, 0, 2, 6, 39).toISOString(), now)).toBe("06:39");
  expect(english.moment(new Date(2027, 0, 1, 6, 39).toISOString(), now)).toContain("1 Jan 2027");
});
