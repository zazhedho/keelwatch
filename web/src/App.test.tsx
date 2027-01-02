import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { focusManager } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { DataTimestamp } from "./components/DataTimestamp";
import { AppError } from "./lib/api";
import { LanguageProvider } from "./lib/i18n";
import { navigate } from "./lib/route";
import { apiError, clearFetch, envelope, installFetch, machine, machineId, monitor, monitorId, page, profile, serviceRows, signedIn, signedOut, type Monitor, type Payload } from "./testing";

// These tests read the Indonesian texts; interface.test.tsx covers English and switching.
beforeEach(() => {
  localStorage.setItem("keelwatch.language", "id");
  window.history.replaceState(null, "", "/");
  window.scrollTo = vi.fn();
});

afterEach(() => {
  cleanup();
  clearFetch();
  vi.useRealTimers();
});

describe("desktop screens", () => {
  it("ticks the visible overview update age", () => {
    const updatedAt = Date.UTC(2027, 0, 1, 0, 0, 0);
    vi.useFakeTimers();
    vi.setSystemTime(updatedAt);
    render(<DataTimestamp updatedAt={updatedAt} />, { wrapper: LanguageProvider });
    expect(screen.getByText("Diperbarui 0 detik lalu")).toBeTruthy();
    act(() => vi.advanceTimersByTime(10_000));
    expect(screen.getByText("Diperbarui 10 detik lalu")).toBeTruthy();
  });

  it("keeps the last update time and tells the user to wait after a 429", () => {
    render(<DataTimestamp updatedAt={Date.now()} error={new AppError("api", 429)} />, { wrapper: LanguageProvider });
    const notice = screen.getByRole("status");
    expect(notice.textContent).toContain("Data terakhir pukul");
    expect(notice.textContent).toContain("Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.");
  });

  it("dates the last fetch when it was on a different local day", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2027, 0, 2, 8));
    const error = new AppError("offline");
    const view = render(<DataTimestamp updatedAt={new Date(2027, 0, 1, 6, 39).valueOf()} error={error} />, { wrapper: LanguageProvider });
    expect(screen.getByRole("status").textContent).toContain("1 Jan 2027");
    view.rerender(<DataTimestamp updatedAt={new Date(2027, 0, 2, 6, 39).valueOf()} error={error} />);
    expect(screen.getByRole("status").textContent).toContain("Data terakhir pukul 06.39");
  });

  it("distinguishes a checked pending service from a service awaiting its first check", async () => {
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([machine()]);
      if (String(requestPath).startsWith("/api/monitors?")) return page([
        monitor({ id: "checked", name: "Checked", state: "pending" }),
        monitor({ id: "new", name: "New", state: "pending", last_checked_at: null }),
      ]);
      throw new Error(`Unexpected path: ${String(requestPath)}`);
    });
    render(<App />);
    await screen.findByRole("link", { name: "Checked" });
    expect(serviceRows()).toEqual(["Checked: Menunggu hasil cek", "New: Menunggu cek pertama"]);
  });

  it("uses server fetch time for uncertain services on overview, server, and service pages", async () => {
    const user = userEvent.setup();
    const observed_at = "2020-01-02T00:00:00Z";
    const up = { state: "up" as const, down_since: null, observed_at };
    const stale = monitor({ ...up, id: "stale", name: "Stale", last_checked_at: "2020-01-01T23:54:59Z", last_latency_ms: 10 });
    const noResponse = monitor({ ...up, id: "no-response", name: "No response", last_checked_at: observed_at });
    const healthy = monitor({ ...up, id: "healthy", name: "Healthy", last_checked_at: "2020-01-01T23:55:00Z", last_latency_ms: 10 });
    const pending = monitor({ id: "pending", name: "Pending", state: "pending" });
    let outage = false;
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path.startsWith("/api/monitors?")) return page([healthy, pending, stale, noResponse, ...(outage ? [monitor()] : [])]);
      if (path === "/api/monitors/stale") return envelope({ ...stale, uptime: { day: null, week: null, month: null } });
      if (path === "/api/monitors/stale/latency") throw apiError(404, "not_found");
      if (path.startsWith("/api/monitors/stale/")) return page([], 1, false, 20);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    expect(await screen.findByText("2 layanan tidak pasti")).toBeTruthy();
    expect(screen.queryByText("Tidak ada layanan mati")).toBeNull();
    expect(serviceRows()).toEqual(["No response: Tidak pasti", "Stale: Tidak pasti", "Pending: Menunggu hasil cek", "Healthy: Hidup"]);
    outage = true;
    await user.click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByRole("heading", { name: "API sedang mati" })).toBeTruthy();
    expect(serviceRows()[0]).toBe("API: Mati");
    expect(screen.getByText("1 hidup, 2 tidak pasti, 1 menunggu hasil cek.")).toBeTruthy();
    await user.click(screen.getByRole("link", { name: "VPS Utama" }));
    await screen.findByRole("link", { name: "Stale" });
    expect(serviceRows()).toEqual(["API: Mati", "No response: Tidak pasti", "Stale: Tidak pasti", "Pending: Menunggu hasil cek", "Healthy: Hidup"]);
    await user.click(screen.getByRole("link", { name: "Stale" }));
    expect(await screen.findByRole("heading", { name: "Stale" })).toBeTruthy();
    expect(screen.getAllByText("Tidak pasti").length).toBeGreaterThan(0);
  });

  it("shows login errors in Indonesian and keeps the submitted address", async () => {
    const user = userEvent.setup();
    signedOut((requestPath) => {
      if (requestPath === "/api/auth/web/login") throw apiError(401, "invalid_credentials");
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "WrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByText("Email atau password salah")).toBeTruthy();
    expect(screen.getByLabelText("Email")).toHaveProperty("value", "rani@example.test");
    expect(screen.queryByText("server text must stay hidden")).toBeNull();
  });

  it.each([
    ["Too many requests asks the user to wait", apiError(429, "too_many_requests"), /Tunggu sebentar/],
    ["Offline keeps the login page and says the server cannot be reached", new TypeError("network"), "Server tidak bisa dihubungi"],
  ])("%s", async (_title, failure, expected) => {
    const user = userEvent.setup();
    signedOut((requestPath) => {
      if (requestPath === "/api/auth/web/login") throw failure;
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "WrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByText(expected)).toBeTruthy();
    expect(screen.getByLabelText("Email")).toHaveProperty("value", "rani@example.test");
  });

  it.each([500, 429])("keeps startup on the account error screen for /me %i", async (status) => {
    installFetch((path) => {
      if (path === "/api/auth/me") return apiError(status, status === 429 ? "too_many_requests" : "internal_error");
      if (path === "/api/settings") return envelope({ language: "id" });
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    expect(await screen.findByText("Akun tidak dapat dimuat.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Coba lagi" })).toBeTruthy();
    expect(screen.queryByLabelText("Email")).toBeNull();
  });

  it("disables the login button while the command is pending", async () => {
    const user = userEvent.setup();
    let finishLogin: (() => void) | undefined;
    signedOut((requestPath) => {
      if (requestPath === "/api/auth/web/login") return new Promise<void>((resolve) => { finishLogin = resolve; });
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(screen.getByRole("button", { name: "Memeriksa…" }).hasAttribute("disabled")).toBe(true);
    finishLogin?.();
  });

  it("locks login mode changes and ignores a second submit while login is pending", async () => {
    const user = userEvent.setup();
    let calls = 0;
    let finishLogin: (() => void) | undefined;
    signedOut((requestPath) => {
      if (requestPath === "/api/auth/web/login") { calls += 1; return new Promise<void>((resolve) => { finishLogin = resolve; }); }
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(screen.getByRole("button", { name: "Lupa password" }).hasAttribute("disabled")).toBe(true);
    fireEvent.submit(screen.getByLabelText("Password").closest("form")!);
    expect(calls).toBe(1);
    finishLogin?.();
  });

  it("opens the overview after a successful login", async () => {
    const user = userEvent.setup();
    let isSignedIn = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return isSignedIn ? envelope(profile()) : apiError(401, "unauthorized");
      if (path === "/api/auth/web/login") { isSignedIn = true; return envelope(undefined); }
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path.startsWith("/api/machines?") || path.startsWith("/api/monitors?")) return page([]);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
  });

  it("opens a service address before and after login", async () => {
    window.history.replaceState(null, "", `/services/${monitorId}`);
    installFetch((path) => {
      if (path === "/api/auth/me") return envelope(profile());
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor({ name: "Direct service" }), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      if (path === "/api/settings") return envelope({ language: "id" });
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Direct service" })).toBeTruthy();
    expect(window.location.pathname).toBe(`/services/${monitorId}`);
  });

  it("keeps a requested service address through login", async () => {
    window.history.replaceState(null, "", `/services/${monitorId}`);
    let loggedIn = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return loggedIn ? envelope(profile()) : apiError(401, "unauthorized");
      if (path === "/api/auth/web/login") { loggedIn = true; return envelope(undefined); }
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor({ name: "Direct service" }), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      if (path === "/api/settings") return envelope({ language: "id" });
      throw new Error(`Unexpected path: ${path}`);
    });
    const user = userEvent.setup();
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByRole("heading", { name: "Direct service" })).toBeTruthy();
    expect(window.location.pathname).toBe(`/services/${monitorId}`);
  });

  it("uses links for card navigation and leaves modified clicks to the browser", async () => {
    signedIn((requestPath) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      return envelope(undefined);
    });
    render(<App />);
    const card = await screen.findByRole("link", { name: "API" });
    const defaultPrevented: boolean[] = [];
    const preventModifiedNavigation = (event: MouseEvent) => {
      defaultPrevented.push(event.defaultPrevented);
      event.preventDefault();
    };
    document.addEventListener("click", preventModifiedNavigation);
    fireEvent.click(card, { metaKey: true });
    fireEvent.click(card, { ctrlKey: true });
    fireEvent.click(card, { shiftKey: true });
    expect(window.location.pathname).toBe("/");
    await userEvent.setup().click(card);
    document.removeEventListener("click", preventModifiedNavigation);
    expect(defaultPrevented).toEqual([false, false, false, true]);
    expect(window.location.pathname).toBe(`/services/${monitorId}`);
  });

  it("signs out after the visible profile poll gets 401 at 30 seconds", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2027-01-01T00:00:00Z"));
    window.history.replaceState(null, "", "/settings");
    let meCalls = 0;
    installFetch((path) => {
      if (path === "/api/auth/me") {
        meCalls += 1;
        return meCalls <= 2 ? envelope(profile()) : apiError(401, "unauthorized");
      }
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      if (path.startsWith("/api/machines?") || path.startsWith("/api/monitors?")) return page([]);
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    await act(async () => { await vi.advanceTimersByTimeAsync(10); });
    expect(screen.getByRole("heading", { name: "Pengaturan" })).toBeTruthy();
    await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
    expect(screen.getByLabelText("Email")).toBeTruthy();
    expect(meCalls).toBeGreaterThanOrEqual(4);
  });

  it("returns to overview with its heading focused after browser Back", async () => {
    signedIn((requestPath) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      return envelope(undefined);
    });
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "API" }));
    await screen.findByRole("heading", { name: "API" });
    await act(async () => { window.history.back(); await new Promise((resolve) => setTimeout(resolve, 0)); });
    const overview = await screen.findByRole("heading", { name: "API sedang mati" });
    expect(document.activeElement).toBe(overview);
    expect(focus.mock.calls.some(([options]) => options?.preventScroll)).toBe(true);
  });

  it("replaces unknown addresses with /", async () => {
    window.history.replaceState(null, "", "/lain");
    signedIn(() => page([]));
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
    expect(window.location.pathname).toBe("/");
  });

  it("closes a settings dialog when browser Back leaves settings", async () => {
    signedIn(() => page([]));
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(await screen.findByRole("button", { name: "Ganti password" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    await act(async () => { window.history.back(); await new Promise((resolve) => setTimeout(resolve, 0)); });
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes server dialogs when history jumps to another server", async () => {
    const otherId = "44444444-4444-4444-8444-444444444444";
    window.history.replaceState(null, "", `/servers/${machineId}`);
    signedIn((path) => {
      if (path === `/api/machines/${machineId}`) return envelope({ ...machine(), name: "First server" });
      if (path === `/api/machines/${otherId}`) return envelope({ ...machine(otherId), name: "Second server" });
      if (String(path).startsWith("/api/monitors?")) return page([]);
      return envelope(undefined);
    });
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "First server" });
    await user.click(screen.getByRole("button", { name: "Ubah server" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    window.history.pushState(null, "", `/servers/${otherId}`);
    fireEvent.popState(window);
    expect(await screen.findByRole("heading", { name: "Second server" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes service dialogs when history jumps to another service", async () => {
    const otherId = "44444444-4444-4444-8444-444444444444";
    window.history.replaceState(null, "", `/services/${monitorId}`);
    signedIn((path) => {
      const value = String(path);
      if (value === `/api/monitors/${monitorId}`) return envelope({ ...monitor({ name: "First service" }), uptime: { day: 99, week: 99, month: 99 } });
      if (value === `/api/monitors/${otherId}`) return envelope({ ...monitor({ id: otherId, name: "Second service" }), uptime: { day: 99, week: 99, month: 99 } });
      if (value === `/api/machines/${machineId}`) return envelope(machine());
      if (value.endsWith("/latency")) throw apiError(404, "not_found");
      if (value.endsWith("/incidents?page=1&limit=20")) return page([], 1, false, 20);
      return envelope(undefined);
    });
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "First service" });
    await user.click(screen.getByRole("button", { name: "Ubah layanan" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    window.history.pushState(null, "", `/services/${otherId}`);
    fireEvent.popState(window);
    expect(await screen.findByRole("heading", { name: "Second service" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("sets localized titles for the overview, server, service, and settings pages", async () => {
    signedIn((requestPath) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      return envelope(undefined);
    });
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("heading", { name: "API sedang mati" });
    expect(document.title).toBe("Ringkasan · Keelwatch");
    await user.click(screen.getByRole("link", { name: "VPS Utama" }));
    await screen.findByRole("heading", { name: "VPS Utama" });
    expect(document.title).toBe("VPS Utama");
    await user.click(screen.getByRole("link", { name: "API" }));
    await screen.findByRole("heading", { name: "API" });
    expect(document.title).toBe("API");
    await user.click(screen.getByRole("link", { name: "Pengaturan" }));
    await screen.findByRole("heading", { name: "Pengaturan" });
    expect(document.title).toBe("Pengaturan · Keelwatch");
  });

  it("uses English titles for the same page types", async () => {
    localStorage.setItem("keelwatch.language", "en");
    signedIn((path) => {
      const value = String(path);
      if (value.startsWith("/api/machines?")) return page([machine()]);
      if (value.startsWith("/api/monitors?")) return page([monitor()]);
      if (value === `/api/machines/${machineId}`) return envelope(machine());
      if (value === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (value.endsWith("/latency")) throw apiError(404, "not_found");
      if (value.endsWith("/incidents?page=1&limit=20")) return page([], 1, false, 20);
      return envelope(undefined);
    });
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("link", { name: "API" });
    expect(document.title).toBe("Overview · Keelwatch");
    await user.click(screen.getByRole("link", { name: "VPS Utama" }));
    await screen.findByRole("heading", { name: "VPS Utama" });
    expect(document.title).toBe("VPS Utama");
    await user.click(screen.getByRole("link", { name: "API" }));
    await screen.findByRole("heading", { name: "API" });
    expect(document.title).toBe("API");
    await user.click(screen.getByRole("link", { name: "Settings" }));
    await screen.findByRole("heading", { name: "Settings" });
    expect(document.title).toBe("Settings · Keelwatch");
  });

  it("clears cached account data and replaces the address when the profile changes", async () => {
    window.history.replaceState(null, "", "/settings");
    let changed = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return envelope({ ...profile(), id: changed ? "44444444-4444-4444-8444-444444444444" : profile().id });
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      if (String(path).startsWith("/api/machines?") || String(path).startsWith("/api/monitors?")) return page([]);
      return envelope(undefined);
    });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Pengaturan" })).toBeTruthy();
    changed = true;
    await act(async () => { focusManager.setFocused(false); focusManager.setFocused(true); });
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
    expect(window.location.pathname).toBe("/");
  });

  it("replaces an unauthorized users settings address with account settings", async () => {
    window.history.replaceState(null, "", "/settings/users");
    signedIn((path) => String(path).startsWith("/api/machines?") ? page([]) : page([]));
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Pengaturan" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Pengguna" })).toBeNull();
    expect(window.location.pathname).toBe("/settings");
  });

  it("checks the session again after 30 seconds while settings is open", async () => {
    window.history.replaceState(null, "", "/settings");
    let checks = 0;
    installFetch((path) => {
      if (path === "/api/auth/me") return ++checks > 2 ? apiError(401, "unauthorized") : envelope(profile());
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      return page([]);
    });
    vi.useFakeTimers();
    render(<App />);
    await act(async () => { await vi.advanceTimersByTimeAsync(100); });
    expect(screen.getByRole("heading", { name: "Pengaturan" })).toBeTruthy();
    act(() => focusManager.setFocused(false));
    await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
    expect(checks).toBe(2);
    await act(async () => { focusManager.setFocused(true); await vi.advanceTimersByTimeAsync(1); });
    expect(checks).toBeGreaterThan(2);
    expect(screen.getByRole("heading", { name: "Masuk" })).toBeTruthy();
  });

  it("keeps typed login fields during a 30-second offline poll and refocus", async () => {
    let offline = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return offline ? Promise.reject(new TypeError("network")) : apiError(401, "unauthorized");
      if (path === "/api/settings") return envelope({ language: "id" });
      if (String(path).startsWith("/api/machines?") || String(path).startsWith("/api/monitors?")) return page([]);
      throw new Error(`Unexpected path: ${path}`);
    });
    const user = userEvent.setup();
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    offline = true;
    vi.useFakeTimers();
    await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
    await act(async () => { focusManager.setFocused(false); focusManager.setFocused(true); await vi.advanceTimersByTimeAsync(1); });
    expect(screen.getByRole("heading", { name: "Masuk" })).toBeTruthy();
    expect(screen.getByLabelText("Email")).toHaveProperty("value", "rani@example.test");
    expect(screen.getByLabelText("Password")).toHaveProperty("value", "StrongPass#9");
  });

  it("remounts the overview with new account data when the profile changes at /", async () => {
    let changed = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return envelope({ ...profile(), id: changed ? "44444444-4444-4444-8444-444444444444" : profile().id });
      if (path === "/api/settings") return envelope({ language: "id" });
      if (String(path).startsWith("/api/machines?")) return page([{ ...machine(), name: changed ? "Account two" : "Account one" }]);
      if (String(path).startsWith("/api/monitors?")) return page([]);
      return envelope([]);
    });
    render(<App />);
    expect(await screen.findByRole("link", { name: "Account one" })).toBeTruthy();
    changed = true;
    await act(async () => { focusManager.setFocused(false); focusManager.setFocused(true); await Promise.resolve(); });
    expect(await screen.findByRole("link", { name: "Account two" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Account one" })).toBeNull();
    expect(window.location.pathname).toBe("/");
  });

  it("puts down services first and treats a new service as waiting for its first check", async () => {
    signedIn((requestPath, { method, body }) => {
      if (requestPath === "/api/machines?page=1&limit=100") return page([machine()]);
      if (requestPath === "/api/monitors?page=1&limit=100") {
        return page([
          monitor({ id: "44444444-4444-4444-8444-444444444444", name: "Hidup", state: "up", down_since: null, last_latency_ms: 81, uptime_24h: 100 }),
          monitor({ id: "55555555-5555-4555-8555-555555555555", name: "Menunggu", state: "up", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null }),
          monitor(),
        ]);
      }
      throw new Error(`Unexpected path: ${String(requestPath)}`);
    });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "API sedang mati" })).toBeTruthy();
    const rows = serviceRows();
    expect(rows).toEqual(["API: Mati", "Menunggu: Menunggu cek pertama", "Hidup: Hidup"]);
    const card = (name: string) => within(screen.getByRole("link", { name }).closest("li")!);
    expect(card("API").getByText(/^\d+ (hari|jam|mnt)$/)).toBeTruthy();
    expect(card("Hidup").getByText("Menjawab dalam 81 ms")).toBeTruthy();
    expect(card("Hidup").getByText("100% hidup 24 jam")).toBeTruthy();
    expect(card("Menunggu").queryByText(/hidup 24 jam/)).toBeNull();
  });

  it("shows outages first, then sorts servers by name and keeps that order in server details", async () => {
    const user = userEvent.setup();
    const healthyMachine = { ...machine("33333333-3333-4333-8333-333333333333"), name: "Aman" };
    const outageMachine = { ...machine("44444444-4444-4444-8444-444444444444"), name: "Down" };
    const service = (id: string, serverId: string, name: string, state: "up" | "down") => monitor({ id, machine_id: serverId, name, state, last_checked_at: "2026-12-31T03:01:00Z", down_since: state === "down" ? "2026-12-31T03:00:00Z" : null });
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([healthyMachine, outageMachine]);
      if (path.startsWith("/api/monitors?") && !path.includes("machine_id")) return page([
        service("a1", healthyMachine.id, "Healthy", "up"), service("d1", outageMachine.id, "Zulu down", "down"), service("d2", outageMachine.id, "Able down", "down"),
      ]);
      if (path === `/api/machines/${outageMachine.id}`) return envelope(outageMachine);
      if (path.includes("machine_id=")) return page([
        service("d1", outageMachine.id, "Zulu down", "down"), service("d2", outageMachine.id, "Able down", "down"),
      ]);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    await screen.findByRole("heading", { name: "2 dari 3 layanan mati" });
    const machineGroups = screen.getAllByRole("region");
    expect(machineGroups.map((node) => within(node).getByRole("heading", { level: 2 }).textContent)).toEqual(["Down", "Aman"]);
    const rows = serviceRows(within(machineGroups[0]!));
    expect(rows).toEqual(["Able down: Mati", "Zulu down: Mati"]);
    await user.click(within(machineGroups[0]!).getByRole("link", { name: "Down" }));
    expect(await screen.findByRole("heading", { name: "Down" })).toBeTruthy();
    const detailRows = serviceRows();
    expect(detailRows).toEqual(["Able down: Mati", "Zulu down: Mati"]);
  });

  it("invites the user to add a server when the account is empty", async () => {
    signedIn(() => page([]));
    render(<App />);
    expect(await screen.findByText("Belum ada server")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Tambah server" })).toBeTruthy();
  });

  it("leaves out the service lines while the services of a removed server are still cached", async () => {
    signedIn((_requestPath) => String(_requestPath).startsWith("/api/machines?") ? page([]) : page([monitor(), monitor({ id: "other", paused: true })]));
    render(<App />);
    expect(await screen.findByText("Belum ada server")).toBeTruthy();
    expect(document.querySelectorAll(".page-heading p:not(.updated-at)")).toHaveLength(0);
  });

  it("keeps the old overview on Offline and labels its last update", async () => {
    let offline = false;
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([machine()]);
      if (String(requestPath).startsWith("/api/monitors?")) return offline ? Promise.reject(new TypeError("network")) : page([monitor()]);
      throw new Error(`Unexpected path: ${String(requestPath)}`);
    });
    render(<App />);
    expect(await screen.findByText("API")).toBeTruthy();
    offline = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Data terakhir pukul/)).toBeTruthy();
    expect(screen.getByText("API")).toBeTruthy();
  });

  it("does not show a partial overview when one first-load list fails", async () => {
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([machine()]);
      if (String(requestPath).startsWith("/api/monitors?")) throw new TypeError("network");
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    expect(await screen.findByRole("button", { name: "Coba lagi" })).toBeTruthy();
    expect(screen.getByText("Server tidak bisa dihubungi")).toBeTruthy();
    expect(screen.queryByText("VPS Utama")).toBeNull();
    expect(screen.queryByText("Tidak ada layanan mati")).toBeNull();
  });

  it("labels any failed refresh that leaves cached data on screen", async () => {
    let fail = false;
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([machine()]);
      if (String(requestPath).startsWith("/api/monitors?")) return fail ? Promise.reject(new TypeError("network")) : page([monitor()]);
      throw new Error(`Unexpected path: ${String(requestPath)}`);
    });
    render(<App />);
    expect(await screen.findByText("API")).toBeTruthy();
    fail = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Data terakhir pukul/)).toBeTruthy();
    expect(screen.getByText(/Server tidak bisa dihubungi/)).toBeTruthy();
    expect(screen.getByText("API")).toBeTruthy();
  });

  it("shows a retry screen on the first Offline load without signing out", async () => {
    signedIn((requestPath, { method, body }) => {
      if ((String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?"))) return Promise.reject(new TypeError("network"));
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    expect(await screen.findByText("Server tidak bisa dihubungi")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Coba lagi" })).toBeTruthy();
    expect(screen.queryByLabelText("Email")).toBeNull();
  });

  it("keeps form values and links translated API errors to their fields", async () => {
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      if (method === "POST" && requestPath === "/api/machines") {
        throw apiError(400, "too_long", "name");
      }
      if (method === "GET") return page([]);
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Tambah server" }));
    const dialog = await screen.findByRole("dialog", { name: "Tambah server" });
    const name = within(dialog).getByLabelText("Nama server");
    await user.type(name, "Nama server yang panjang");
    await user.type(within(dialog).getByLabelText("Catatan"), "Catatan tersimpan");
    await user.click(within(dialog).getByRole("button", { name: "Simpan server" }));
    const error = await within(dialog).findByText("Nama terlalu panjang.");
    expect(name.getAttribute("aria-describedby")).toContain(error.id);
    expect(name).toHaveProperty("value", "Nama server yang panjang");
    expect(screen.queryByText("server text must stay hidden")).toBeNull();
  });

  it("names a server and its service count before deletion", async () => {
    const user = userEvent.setup();
    const record = { ...machine(), monitors: { up: 1, down: 1, pending: 0, paused: 1 } };
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([record]);
      if (String(requestPath).startsWith("/api/monitors?")) return page([monitor(), monitor({ id: "66666666-6666-4666-8666-666666666666", name: "Lain" })]);
      if (requestPath === `/api/machines/${machineId}`) return envelope(record);
      throw new Error(`Unexpected request: ${String(method)} ${String(requestPath)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    expect(within(dialog).getByText("Server VPS Utama dan 3 layanan akan dihapus.")).toBeTruthy();
  });

  it("uses the server's complete service count and disables deletion when that count is stale", async () => {
    const user = userEvent.setup();
    const record = { ...machine(), monitors: { up: 2, down: 1, pending: 3, paused: 4 } };
    let failMachine = false;
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([record]);
      if (String(requestPath).startsWith("/api/monitors?")) return page([monitor()]);
      if (requestPath === `/api/machines/${machineId}`) return failMachine ? Promise.reject(new TypeError("network")) : envelope(record);
      return envelope(undefined);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    let dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    expect(within(dialog).getByText("Server VPS Utama dan 10 layanan akan dihapus.")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Batal" }));
    failMachine = true;
    await user.click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Server tidak bisa dihubungi/)).toBeTruthy();
    await user.click(screen.getAllByRole("button", { name: "Hapus server" })[0]!);
    dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    expect(await within(dialog).findByText("Jumlah layanan belum dapat dipastikan. Perbarui data sebelum menghapus server.")).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: "Hapus server" }).hasAttribute("disabled")).toBe(true);
  });

  it("returns to the overview when a server detail or delete reply is 404", async () => {
    const user = userEvent.setup();
    let missing = false;
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/machines/${machineId}` && method === "GET") {
        if (missing) throw apiError(404, "not_found");
        return envelope(machine());
      }
      if (path === `/api/machines/${machineId}` && method === "DELETE") throw apiError(404, "not_found");
      return envelope(undefined);
    });
    render(<App />);
    missing = true;
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    expect(await screen.findByText("Server tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "API sedang mati" })).toBeTruthy();
    missing = false;
    await user.click(screen.getByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    await user.click(within(dialog).getByRole("button", { name: "Hapus server" }));
    expect(await screen.findByText("Server tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "API sedang mati" })).toBeTruthy();
  });

  it("returns to the server or overview when a service disappears", async () => {
    const user = userEvent.setup();
    let missing = false;
    let deleteMissing = false;
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && !path.includes("machine_id")) return page([monitor()]);
      if (path.includes("machine_id=")) return page([monitor()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}` && method === "DELETE" && deleteMissing) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}` && method === "GET") {
        if (missing) throw apiError(404, "not_found");
        return envelope({ ...monitor(), uptime: { day: 98, week: 98, month: 98 } });
      }
      return envelope(undefined);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    missing = true;
    await user.click(await screen.findByRole("link", { name: "API" }));
    expect(await screen.findByText("Layanan tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "VPS Utama" })).toBeTruthy();
    missing = false;
    deleteMissing = true;
    await user.click(screen.getByRole("link", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Hapus layanan" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus layanan" });
    await user.click(within(dialog).getByRole("button", { name: "Hapus layanan" }));
    expect(await screen.findByText("Layanan tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "VPS Utama" })).toBeTruthy();
  });

  it("shows uncertain checks without a fake reason and the length of ended incidents", async () => {
    const user = userEvent.setup();
    const incident = { id: "99999999-9999-4999-8999-999999999999", started_at: "2026-12-31T03:00:00Z", ended_at: "2026-12-31T03:05:00Z", error_kind: "status", status_code: 500 };
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && method === "GET") return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 98.21, week: 98.2, month: 98.2 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) return page([
        { checked_at: "2026-12-31T03:04:00Z", outcome: "unknown", status_code: null, latency_ms: null, error_kind: null },
        { checked_at: "2026-12-31T03:03:00Z", outcome: "up", status_code: 200, latency_ms: 8, error_kind: null },
      ], 1, true, 20);
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([incident], 1, false, 20);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Lihat semua hasil cek" }));
    const checks = await screen.findByRole("region", { name: "Hasil cek" });
    expect(await within(checks).findByText("Tidak pasti")).toBeTruthy();
    expect(within(checks).getByText("Hasil tidak pasti")).toBeTruthy();
    expect(within(checks).queryByText("Pemeriksaan gagal")).toBeNull();
    const incidents = screen.getByRole("region", { name: "Riwayat gangguan" });
    expect(within(incidents).getByText("Mati 5 menit")).toBeTruthy();
    expect(within(incidents).queryByText(/Masih berlangsung/)).toBeNull();
    expect(screen.getAllByText("98,21%")).toHaveLength(1);
    expect(screen.getByText("Cek terakhir")).toBeTruthy();
  });

  it("deduplicates history after a new check shifts the next page and blocks a second fetch", async () => {
    const user = userEvent.setup();
    const overlapCheck = { checked_at: "2026-12-31T02:59:00Z", outcome: "up", status_code: 200, latency_ms: 7, error_kind: null };
    const olderCheck = { ...overlapCheck, checked_at: "2026-12-31T02:58:00Z", latency_ms: 6 };
    let pageTwoCalls = 0;
    let finishPageTwo: ((value: unknown) => void) | undefined;
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && method === "GET") return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) return page([{ ...overlapCheck, checked_at: "2026-12-31T03:00:00Z" }, overlapCheck], 1, true, 20);
      if (path === `/api/monitors/${monitorId}/checks?page=2&limit=20`) {
        pageTwoCalls += 1;
        return new Promise((resolve) => { finishPageTwo = resolve; });
      }
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([{ id: "99999999-9999-4999-8999-999999999991", started_at: "2026-12-31T03:00:00Z", ended_at: null, error_kind: "status", status_code: 500 }], 1, true, 20);
      if (path === `/api/monitors/${monitorId}/incidents?page=2&limit=20`) return page([
        { id: "99999999-9999-4999-8999-999999999991", started_at: "2026-12-31T03:00:00Z", ended_at: null, error_kind: "status", status_code: 500 },
        { id: "99999999-9999-4999-8999-999999999992", started_at: "2026-12-31T02:00:00Z", ended_at: null, error_kind: "timeout", status_code: null },
      ], 2, false, 20);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Lihat semua hasil cek" }));
    const checks = await screen.findByRole("region", { name: "Hasil cek" });
    await user.click(await within(checks).findByRole("button", { name: "Muat lagi" }));
    const loading = within(checks).getByRole("button", { name: "Memuat…" });
    expect(loading.hasAttribute("disabled")).toBe(true);
    fireEvent.click(loading);
    expect(pageTwoCalls).toBe(1);
    const insertedBetweenReads = { ...overlapCheck, checked_at: "2026-12-31T03:01:00Z" };
    const recordsAfterInsert = [insertedBetweenReads, { ...overlapCheck, checked_at: "2026-12-31T03:00:00Z" }, overlapCheck, olderCheck];
    finishPageTwo?.(page(recordsAfterInsert.slice(2), 2, false, 20));
    await within(checks).findByText("6 ms");
    await waitFor(() => expect(within(checks).getAllByText("7 ms")).toHaveLength(2));
    const incidents = screen.getByRole("region", { name: "Riwayat gangguan" });
    await user.click(within(incidents).getByRole("button", { name: "Muat lagi" }));
    await waitFor(() => expect(within(incidents).getAllByRole("article")).toHaveLength(2));
    expect(within(incidents).getAllByText("Menjawab dengan status 500")).toHaveLength(1);
  });

  it("routes superadmins with empty permissions to the user list", async () => {
    signedIn((requestPath, { method, body }) => {
      if (requestPath === "/api/users?page=1&limit=100") return page([]);
      if ((String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?"))) return page([]);
      throw new Error(`Unexpected path: ${requestPath}`);
    }, [], "superadmin");
    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(screen.getByRole("link", { name: "Pengguna" }));
    expect(await screen.findByText("Belum ada pengguna.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Undang pengguna" })).toBeTruthy();
  });

  it("shows password rules beside the new password field", async () => {
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      if (requestPath === "/api/auth/sessions") return envelope([]);
      if (String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?")) return page([]);
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(screen.getByRole("button", { name: "Ganti password" }));
    const password = await screen.findByLabelText("Password baru");
    const hint = screen.getByText(/Gunakan 8–64 karakter/);
    expect(password.getAttribute("aria-describedby")).toContain(hint.id);
    expect(screen.getByText(/Tambahkan sedikitnya satu huruf kecil/)).toBeTruthy();
    expect(screen.getByText(/Jangan gunakan nama lengkap/)).toBeTruthy();
  });

  it("keeps dialog cancellation available after idle and restores focus to its opener", async () => {
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      if ((String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?"))) return page([]);
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    const opener = await screen.findByRole("button", { name: "Tambah server" });
    await user.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Tambah server" });
    await user.click(within(dialog).getByRole("button", { name: "Batal" }));
    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it("blocks cancel and duplicate submit while a server save is pending, then focuses the page heading", async () => {
    const user = userEvent.setup();
    let createCalls = 0;
    let finishCreate: ((value: unknown) => void) | undefined;
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?")) return page([]);
      if (String(requestPath).startsWith("/api/monitors?")) return page([]);
      if (method === "POST" && requestPath === "/api/machines") {
        createCalls += 1;
        return new Promise((resolve) => { finishCreate = resolve; });
      }
      if (requestPath === `/api/machines/${machineId}`) return envelope({ ...machine(), name: "VPS Baru" });
      throw new Error(`Unexpected request: ${String(method)} ${String(requestPath)}`);
    });
    render(<App />);
    const opener = await screen.findByRole("button", { name: "Tambah server" });
    await user.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Tambah server" });
    await user.type(within(dialog).getByLabelText("Nama server"), "VPS Baru");
    await user.click(within(dialog).getByRole("button", { name: "Simpan server" }));
    expect(within(dialog).getByRole("button", { name: "Batal" }).hasAttribute("disabled")).toBe(true);
    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(screen.getByRole("dialog", { name: "Tambah server" })).toBeTruthy();
    fireEvent.submit(within(dialog).getByLabelText("Nama server").closest("form")!);
    expect(createCalls).toBe(1);
    finishCreate?.(envelope({ ...machine(), name: "VPS Baru" }, 201));
    await waitFor(() => expect(screen.getByRole("heading", { name: "VPS Baru" })).toBeTruthy());
    expect(document.activeElement).toBe(screen.getByRole("heading", { name: "VPS Baru" }));
  });

  it("does not navigate to a created server after leaving the add dialog", async () => {
    const user = userEvent.setup();
    let finishCreate: ((value: unknown) => void) | undefined;
    signedIn((path, { method }) => {
      if (String(path).startsWith("/api/machines?")) return page([]);
      if (String(path).startsWith("/api/monitors?")) return page([]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (method === "POST" && path === "/api/machines") return new Promise((resolve) => { finishCreate = resolve; });
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Tambah server" }));
    const dialog = await screen.findByRole("dialog", { name: "Tambah server" });
    await user.type(within(dialog).getByLabelText("Nama server"), "Server lambat");
    await user.click(within(dialog).getByRole("button", { name: "Simpan server" }));
    navigate({ name: "settings", tab: "account" });
    await waitFor(() => expect(window.location.pathname).toBe("/settings"));
    finishCreate?.(envelope(machine(), 201));
    await act(async () => { await Promise.resolve(); });
    expect(window.location.pathname).toBe("/settings");
  });

  it("does not navigate back after a server delete finishes off its page", async () => {
    const user = userEvent.setup();
    let finishDelete: (() => void) | undefined;
    signedIn((path, { method }) => {
      if (String(path).startsWith("/api/machines?")) return page([machine()]);
      if (String(path).startsWith("/api/monitors?")) return page([]);
      if (path === `/api/machines/${machineId}` && method === "GET") return envelope(machine());
      if (path === `/api/machines/${machineId}` && method === "DELETE") return new Promise((resolve) => { finishDelete = () => resolve(envelope(undefined)); });
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    await user.click(await screen.findByRole("dialog").then((dialog) => within(dialog).getByRole("button", { name: "Hapus server" })));
    navigate({ name: "settings", tab: "account" });
    await waitFor(() => expect(window.location.pathname).toBe("/settings"));
    finishDelete?.();
    await act(async () => { await Promise.resolve(); });
    expect(window.location.pathname).toBe("/settings");
  });

  it("does not navigate to a created service after leaving the add dialog", async () => {
    const user = userEvent.setup();
    let finishCreate: ((value: unknown) => void) | undefined;
    signedIn((path, { method }) => {
      if (String(path).startsWith("/api/machines?")) return page([machine()]);
      if (String(path).startsWith("/api/monitors?")) return page([]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      if (method === "POST" && path === "/api/monitors") return new Promise((resolve) => { finishCreate = resolve; });
      if (path === "/api/settings") return envelope({ language: "id" });
      if (path === "/api/auth/sessions") return envelope([]);
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Tambah layanan" }));
    const dialog = await screen.findByRole("dialog", { name: "Tambah layanan" });
    await user.type(within(dialog).getByLabelText("Nama layanan"), "Layanan lambat");
    await user.type(within(dialog).getByLabelText("Alamat layanan"), "https://example.com");
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    navigate({ name: "settings", tab: "account" });
    await waitFor(() => expect(window.location.pathname).toBe("/settings"));
    finishCreate?.(envelope(monitor({ name: "Layanan lambat" }), 201));
    await act(async () => { await Promise.resolve(); });
    expect(window.location.pathname).toBe("/settings");
  });

  it("does not navigate back after a service delete finishes off its page", async () => {
    const user = userEvent.setup();
    let finishDelete: (() => void) | undefined;
    signedIn((path, { method }) => {
      const requestPath = String(path);
      if (requestPath.startsWith("/api/machines?")) return page([machine()]);
      if (requestPath.startsWith("/api/monitors?")) return page([monitor()]);
      if (requestPath === `/api/machines/${machineId}`) return envelope(machine());
      if (requestPath === `/api/monitors/${monitorId}` && method === "GET") return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (requestPath === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (requestPath === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([], 1, false, 20);
      if (requestPath === `/api/monitors/${monitorId}` && method === "DELETE") return new Promise((resolve) => { finishDelete = () => resolve(envelope(undefined)); });
      if (requestPath === "/api/settings") return envelope({ language: "id" });
      if (requestPath === "/api/auth/sessions") return envelope([]);
      throw new Error(`Unexpected path: ${String(path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Hapus layanan" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Hapus layanan" }));
    navigate({ name: "settings", tab: "account" });
    await waitFor(() => expect(window.location.pathname).toBe("/settings"));
    finishDelete?.();
    await act(async () => { await Promise.resolve(); });
    expect(window.location.pathname).toBe("/settings");
  });

  it("validates expected status as an integer from 100 through 599", async () => {
    const user = userEvent.setup();
    let createCalls = 0;
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && method === "GET") return page([]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (method === "POST" && path === "/api/monitors") { createCalls += 1; return envelope(monitor(), 201); }
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: null, week: null, month: null } });
      if (path.startsWith(`/api/monitors/${monitorId}/checks?`) || path.startsWith(`/api/monitors/${monitorId}/incidents?`)) return page([]);
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      throw new Error(`Unexpected request: ${method} ${String(requestPath)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Tambah layanan" }));
    const dialog = await screen.findByRole("dialog", { name: "Tambah layanan" });
    await user.type(within(dialog).getByLabelText("Nama layanan"), "Contoh");
    await user.type(within(dialog).getByLabelText("Alamat layanan"), "https://example.com");
    const status = within(dialog).getByLabelText("Status yang diharapkan (opsional)");
    await user.type(status, "99");
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    expect(await within(dialog).findByText("Status harus berupa bilangan bulat antara 100 dan 599.")).toBeTruthy();
    expect(createCalls).toBe(0);
    await user.clear(status);
    await user.type(status, "200.5");
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    expect(await within(dialog).findByText("Status harus berupa bilangan bulat antara 100 dan 599.")).toBeTruthy();
    expect(createCalls).toBe(0);
    await user.clear(status);
    Object.defineProperty(status, "validity", { configurable: true, value: { badInput: true } });
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    expect(await within(dialog).findByText("Status harus berupa bilangan bulat antara 100 dan 599.")).toBeTruthy();
    expect(createCalls).toBe(0);
    Reflect.deleteProperty(status, "validity");
    await user.clear(status);
    await user.type(status, "599");
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    await waitFor(() => expect(createCalls).toBe(1));
  });

  it("adds a service, pauses it, resumes it, pages checks, and deletes it", async () => {
    const user = userEvent.setup();
    let currentMonitor = monitor({ state: "pending", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null });
    let createdBody: Payload | undefined;
    let checkReads = 0;
    let incidentReads = 0;
    const detail = () => envelope({ ...currentMonitor, uptime: { day: null, week: null, month: null } });
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && method === "GET") return page([]);
      if (path === `/api/machines/${machineId}` && method === "GET") return envelope(machine());
      if (path === "/api/monitors" && method === "POST") {
        createdBody = body as Payload;
        currentMonitor = monitor({ name: String(createdBody.name), url: String(createdBody.url), machine_id: String(createdBody.machine_id), state: "pending", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null });
        return envelope(currentMonitor, 201);
      }
      if (path === `/api/monitors/${monitorId}` && method === "GET") return detail();
      if (path === `/api/monitors/${monitorId}` && method === "PUT") {
        currentMonitor = { ...currentMonitor, ...(body as Partial<Monitor>) };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/pause` && method === "POST") {
        currentMonitor = { ...currentMonitor, paused: true };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/resume` && method === "POST") {
        currentMonitor = { ...currentMonitor, paused: false };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) { checkReads += 1; return page([{ checked_at: "2026-12-31T03:00:00Z", outcome: "down", status_code: 500, latency_ms: 8, error_kind: "status" }], 1, true, 20); }
      if (path === `/api/monitors/${monitorId}/checks?page=2&limit=20`) return page([{ checked_at: "2026-12-31T02:59:00Z", outcome: "up", status_code: 200, latency_ms: 7, error_kind: null }], 2, false, 20);
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) { incidentReads += 1; return page([], 1, false, 20); }
      if (path === `/api/monitors/${monitorId}/latency`) throw apiError(404, "not_found");
      if (method === "DELETE" && path === `/api/monitors/${monitorId}`) return envelope(undefined);
      throw new Error(`Unexpected request: ${String(method)} ${path}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Tambah layanan" }));
    const dialog = await screen.findByRole("dialog", { name: "Tambah layanan" });
    await user.type(within(dialog).getByLabelText("Nama layanan"), "Contoh API");
    await user.type(within(dialog).getByLabelText("Alamat layanan"), "https://example.com/health");
    await user.click(within(dialog).getByRole("button", { name: "Simpan layanan" }));
    expect(await screen.findByText("https://example.com/health")).toBeTruthy();
    expect(createdBody).toMatchObject({ machine_id: machineId, name: "Contoh API", url: "https://example.com/health", expected_status: null });
    expect(screen.queryByRole("link", { name: "https://example.com/health" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Jeda" }));
    expect(await screen.findByRole("button", { name: "Lanjutkan" })).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Status" })).getByText("Jeda")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Lanjutkan" }));
    expect(await screen.findByRole("button", { name: "Jeda" })).toBeTruthy();
    expect(screen.getByText("Menunggu cek pertama")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Lihat semua hasil cek" }));
    await waitFor(() => expect(checkReads).toBe(1));
    await waitFor(() => expect(incidentReads).toBeGreaterThan(1));
    await user.click(screen.getByRole("button", { name: "Ubah layanan" }));
    const edit = await screen.findByRole("dialog", { name: "Ubah layanan" });
    const name = within(edit).getByLabelText("Nama layanan");
    await user.clear(name);
    await user.type(name, "API baru");
    await user.click(within(edit).getByRole("button", { name: "Simpan layanan" }));
    expect(await screen.findByRole("heading", { name: "API baru" })).toBeTruthy();
    await waitFor(() => expect(checkReads).toBeGreaterThan(1));
    await waitFor(() => expect(incidentReads).toBeGreaterThan(2));
    const checksSection = screen.getByRole("region", { name: "Hasil cek" });
    expect(within(checksSection).getByText("Menjawab dengan status 500")).toBeTruthy();
    await user.click(within(checksSection).getByRole("button", { name: "Muat lagi" }));
    expect(await within(checksSection).findByText("7 ms")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Hapus layanan" }));
    const deleteDialog = await screen.findByRole("dialog", { name: "Hapus layanan" });
    await user.click(within(deleteDialog).getByRole("button", { name: "Hapus layanan" }));
    expect(await screen.findByRole("heading", { name: "VPS Utama" })).toBeTruthy();
    expect(window.location.pathname).toBe(`/servers/${machineId}`);
    expect(screen.queryByText("Layanan tidak lagi tersedia.")).toBeNull();
    await act(async () => { window.history.back(); await new Promise((resolve) => setTimeout(resolve, 0)); });
    expect(await screen.findByRole("heading", { name: "VPS Utama" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "API baru" })).toBeNull();
    expect(window.location.pathname).toBe(`/servers/${machineId}`);
  });

  it("offers invitation resend after success", async () => {
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?")) return page([]);
      if (requestPath === "/api/users?page=1&limit=100") return page([]);
      if (requestPath === "/api/users" && method === "POST") return null;
      if (requestPath === "/api/auth/password/forgot") return null;
      throw new Error(`Unexpected path: ${requestPath}`);
    }, ["users:list", "users:create"]);
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(screen.getByRole("link", { name: "Pengguna" }));
    await user.click(await screen.findByRole("button", { name: "Undang pengguna" }));
    await user.type(await screen.findByLabelText("Nama pengguna"), "Bima");
    await user.type(screen.getByLabelText("Email pengguna"), "bima@example.test");
    await user.click(screen.getByRole("button", { name: "Kirim undangan" }));
    expect(await screen.findByText("Email undangan diminta")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(await screen.findAllByText("Email undangan diminta")).toHaveLength(1);
  });

  it("treats invite_mail_failed as an existing account and only offers resend", async () => {
    const user = userEvent.setup();
    let inviteCalls = 0;
    let resendCalls = 0;
    let userListCalls = 0;
    const resendEmails: string[] = [];
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?")) return page([]);
      if (String(requestPath).startsWith("/api/users?")) { userListCalls += 1; return page([]); }
      if (requestPath === "/api/users" && method === "POST") {
        inviteCalls += 1;
        expect(body).toMatchObject({ name: "Bima", email: "bima@example.test" });
        throw apiError(502, "invite_mail_failed");
      }
      if (requestPath === "/api/auth/password/forgot") {
        resendCalls += 1;
        resendEmails.push(String(body?.email));
        if (resendCalls === 1) throw apiError(429, "too_many_requests");
        return null;
      }
      throw new Error(`Unexpected path: ${requestPath}`);
    }, ["users:list", "users:create"]);
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(screen.getByRole("link", { name: "Pengguna" }));
    await user.click(await screen.findByRole("button", { name: "Undang pengguna" }));
    await user.type(await screen.findByLabelText("Nama pengguna"), "Bima");
    await user.type(screen.getByLabelText("Email pengguna"), "bima@example.test");
    await user.click(screen.getByRole("button", { name: "Kirim undangan" }));
    expect(await screen.findByText(/Akun sudah dibuat/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Kirim undangan" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(await screen.findByText("Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.")).toBeTruthy();
    expect(inviteCalls).toBe(1);
    expect(resendCalls).toBe(1);
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(await screen.findAllByText("Email undangan diminta")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Kirim undangan" })).toBeNull();
    expect(resendEmails).toEqual(["bima@example.test", "bima@example.test"]);
    expect(userListCalls).toBeGreaterThan(1);
    const email = screen.getByLabelText("Email pengguna");
    await user.clear(email);
    await user.type(email, "bima-baru@example.test");
    expect(screen.getByRole("button", { name: "Kirim undangan" })).toBeTruthy();
  });

  it("hides Pengguna when the profile has no users permission", async () => {
    signedIn(() => page([]));
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("link", { name: "Pengaturan" }));
    expect(screen.queryByRole("button", { name: "Pengguna" })).toBeNull();
  });

  it("changes the password, signs out other devices, and returns to login after signing out", async () => {
    const user = userEvent.setup();
    const currentSession = { id: "77777777-7777-4777-8777-777777777777", ip: "127.0.0.1", user_agent: "Keelwatch", login_at: "2026-12-31T03:00:00Z", last_activity: "2026-12-31T03:01:00Z", current: true };
    const oldSession = { ...currentSession, id: "88888888-8888-4888-8888-888888888888", user_agent: "Other device", current: false };
    let remaining = [currentSession, oldSession];
    const calls: string[] = [];
    signedIn((requestPath, { method, body }) => {
      if (String(requestPath).startsWith("/api/machines?") || String(requestPath).startsWith("/api/monitors?")) return page([]);
      if (requestPath === "/api/auth/logout") { calls.push("logout"); return null; }
      if (requestPath === "/api/auth/password") {
        calls.push("change_password");
        expect(body).toMatchObject({ current_password: "OldPass#9", new_password: "NewPass#8" });
        return null;
      }
      if (requestPath === "/api/auth/sessions" && method === "GET") return envelope(remaining);
      if (requestPath === "/api/auth/sessions" && method === "DELETE") {
        calls.push("end_others");
        remaining = [currentSession];
        return envelope(undefined);
      }
      if (requestPath === `/api/auth/sessions/${oldSession.id}` && method === "DELETE") {
        calls.push("end_one");
        remaining = [currentSession, { ...oldSession, id: "99999999-9999-4999-8999-999999999999", user_agent: "Third device" }];
        return envelope(undefined);
      }
      throw new Error(`Unexpected request: ${String(method)} ${String(requestPath)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(screen.getByRole("button", { name: "Ganti password" }));
    await user.type(await screen.findByLabelText("Password saat ini"), "OldPass#9");
    await user.type(screen.getByLabelText("Password baru"), "NewPass#8");
    await user.click(screen.getByRole("button", { name: "Simpan password" }));
    expect(await screen.findByText("Password sudah diganti.")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("button", { name: "Keluarkan Keelwatch" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Keluarkan Other device" }));
    await user.click(await screen.findByRole("button", { name: "Keluarkan semua yang lain" }));
    await waitFor(() => expect(screen.queryByText("Third device")).toBeNull());
    await user.click(screen.getByRole("button", { name: "Keluar" }));
    expect(await screen.findByLabelText("Email")).toBeTruthy();
    expect(calls).toEqual(["change_password", "end_one", "end_others", "logout"]);
  });

  it("returns to login when signed out and removes the previous account's data", async () => {
    const user = userEvent.setup();
    let signedOutNow = false;
    let newAccount = false;
    installFetch((path) => {
      if (path === "/api/auth/me") return envelope({ ...profile(), name: newAccount ? "Bima" : "Rani" });
      if (path.startsWith("/api/machines?")) return page(newAccount ? [{ ...machine("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"), name: "Server Bima" }] : [machine()]);
      if (path.startsWith("/api/monitors?")) {
        return page(newAccount ? [monitor({ id: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", machine_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", name: "Layanan Bima", state: "up" })] : [monitor()]);
      }
      if (path === `/api/machines/${machineId}`) {
        if (!signedOutNow) return envelope(machine());
        return apiError(401, "unauthorized");
      }
      if (path === "/api/auth/web/login") {
        signedOutNow = false;
        newAccount = true;
        return envelope(undefined);
      }
      return page([]);
    });
    render(<App />);
    expect(await screen.findByText("VPS Utama")).toBeTruthy();
    signedOutNow = true;
    await user.click(screen.getByRole("link", { name: "VPS Utama" }));
    await screen.findByLabelText("Email");
    expect(screen.queryByText("VPS Utama")).toBeNull();
    await user.type(screen.getByLabelText("Email"), "bima@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByText("Layanan Bima")).toBeTruthy();
    expect(screen.queryByText("API")).toBeNull();
    await user.click(screen.getByRole("link", { name: "Pengaturan" }));
    expect(screen.getByText("Bima")).toBeTruthy();
  });
});

describe("failed lists", () => {
  it.each([
    ["id", "Anda belum keluar. Periksa koneksi lalu coba lagi."],
    ["en", "You are still signed in. Check the connection and try again."],
  ] as const)("keeps the settings page after an offline sign-out in %s", async (language, expected) => {
    localStorage.setItem("keelwatch.language", language);
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      if (requestPath === "/api/auth/logout") throw new TypeError("network");
      if (requestPath === "/api/settings") return envelope({ language });
      if (requestPath === "/api/auth/sessions") return page([]);
      if (String(requestPath).startsWith("/api/machines?")) return page([]);
      return page([]);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: language === "id" ? "Pengaturan" : "Settings" }));
    await user.click(await screen.findByRole("button", { name: language === "id" ? "Keluar" : "Sign out" }));
    expect(await screen.findByText(expected)).toBeTruthy();
    expect(screen.getByRole("heading", { name: language === "id" ? "Pengaturan" : "Settings" })).toBeTruthy();
  });

  it("does not claim that a server or service has no data when loading it failed", async () => {
    const user = userEvent.setup();
    signedIn((requestPath, { method, body }) => {
      const path = String(requestPath);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path.startsWith("/api/monitors?machine_id=")) return Promise.reject(apiError(500, "internal_server_error"));
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 98.2, week: null, month: null } });
      return Promise.reject(apiError(500, "internal_server_error"));
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "VPS Utama" }));
    await screen.findByText("Permintaan gagal. Coba lagi.");
    expect(screen.queryByText(/Belum ada layanan/)).toBeNull();
    await user.click(screen.getByRole("link", { name: "Kembali ke ringkasan" }));
    await user.click(await screen.findByRole("link", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Lihat semua hasil cek" }));
    await waitFor(() => expect(screen.getAllByText("Permintaan gagal. Coba lagi.")).toHaveLength(3));
    expect(screen.queryByText("Belum ada hasil cek.")).toBeNull();
    expect(screen.queryByText("Belum ada gangguan.")).toBeNull();
  });
});
