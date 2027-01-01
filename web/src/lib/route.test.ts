import { describe, expect, it } from "vitest";

import { parsePath, pathOf, type Page } from "./route";

describe("page addresses", () => {
  const pages: [string, Page][] = [
    ["/", { name: "overview" }],
    ["/servers/11111111-1111-4111-8111-111111111111", { name: "machine", id: "11111111-1111-4111-8111-111111111111" }],
    ["/services/22222222-2222-4222-8222-222222222222", { name: "monitor", id: "22222222-2222-4222-8222-222222222222" }],
    ["/settings", { name: "settings", tab: "account" }],
    ["/settings/users", { name: "settings", tab: "users" }],
  ];

  it.each(pages)("round trips %s", (path, page) => {
    expect(parsePath(path)).toEqual(page);
    expect(pathOf(page)).toBe(path);
  });

  it.each(["/servers/x", "/lain"])("rejects %s", (path) => {
    expect(parsePath(path)).toBeNull();
  });

  it.each(pages)("accepts a trailing slash for %s", (path, page) => {
    expect(parsePath(`${path}/`)).toEqual(page);
  });
});
