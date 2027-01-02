import { afterEach, describe, expect, it, vi } from "vitest";

import { navigate, parsePath, pathOf, subscribe, type Page } from "./route";

afterEach(() => {
  window.history.replaceState(null, "", "/");
  vi.restoreAllMocks();
});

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

  it("scrolls to top on replacement navigation", () => {
    window.history.replaceState(null, "", "/settings");
    const scrollTo = vi.spyOn(window, "scrollTo").mockImplementation(() => undefined);
    const unsubscribe = subscribe(() => undefined);
    navigate({ name: "overview" }, { replace: true });
    expect(scrollTo).toHaveBeenCalledWith(0, 0);
    unsubscribe();
  });

  it("corrects an unknown address without scrolling", () => {
    window.history.replaceState(null, "", "/unknown");
    const scrollTo = vi.spyOn(window, "scrollTo").mockImplementation(() => undefined);
    const unsubscribe = subscribe(() => undefined);
    expect(window.location.pathname).toBe("/");
    expect(scrollTo).not.toHaveBeenCalled();
    unsubscribe();
  });
});
