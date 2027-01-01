import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";

import { App } from "./App";
import { DataTimestamp } from "./components/DataTimestamp";
import { AppError } from "./lib/api";

type Payload = Record<string, unknown>;
type Machine = {
  id: string;
  name: string;
  note: string;
  monitors: { up: number; down: number; pending: number; paused: number };
  created_at: string;
  updated_at: string;
};
type Monitor = {
  id: string;
  machine_id: string;
  name: string;
  url: string;
  expected_status: number | null;
  paused: boolean;
  state: "pending" | "up" | "down";
  down_since: string | null;
  last_checked_at: string | null;
  observed_at?: string;
  last_latency_ms: number | null;
  uptime_24h: number | null;
  created_at: string;
  updated_at: string;
};

const machineId = "11111111-1111-4111-8111-111111111111";
const monitorId = "22222222-2222-4222-8222-222222222222";
const profile = (permissions: string[] = [], role = "user") => ({
  id: "33333333-3333-4333-8333-333333333333",
  name: "Rani",
  email: "rani@example.test",
  role,
  permissions,
});
const machine = (id = machineId): Machine => ({
  id,
  name: "VPS Utama",
  note: "Produksi",
  monitors: { up: 0, down: 1, pending: 0, paused: 0 },
  created_at: "2026-12-31T03:00:00Z",
  updated_at: "2026-12-31T03:00:00Z",
});
const monitor = (overrides: Partial<Monitor> = {}): Monitor => ({
  id: monitorId,
  machine_id: machineId,
  name: "API",
  url: "https://example.com/health",
  expected_status: null,
  paused: false,
  state: "down",
  down_since: "2026-12-31T03:00:00Z",
  last_checked_at: "2026-12-31T03:01:00Z",
  observed_at: "2026-12-31T03:02:00Z",
  last_latency_ms: null,
  uptime_24h: 98.2,
  created_at: "2026-12-31T03:00:00Z",
  updated_at: "2026-12-31T03:00:00Z",
  ...overrides,
});
const serviceRows = (scope: Pick<typeof screen, "getAllByRole"> = screen) =>
  scope.getAllByRole("row").slice(1).map((row) => within(row).getAllByRole("cell").slice(0, 2).map((cell) => cell.textContent?.replace(/^. /, "")).reverse().join(": "));
const logId = "00000000-0000-4000-8000-000000000000";
const page = <T,>(data: T[], current_page = 1, next_page = false, limit = 100) => {
  const total_data = next_page ? current_page * limit + 1 : Math.max(0, (current_page - 1) * limit + data.length);
  return {
    log_id: logId,
    code: 200,
    status: true,
    message: "success",
    data,
    total_data,
    total_pages: total_data === 0 ? 0 : Math.ceil(total_data / limit),
    current_page,
    next_page,
    prev_page: current_page > 1,
    limit,
  };
};
const envelope = <T,>(data: T, code = 200) => ({
  log_id: logId,
  code,
  status: true,
  message: "success",
  ...(data === undefined ? {} : { data }),
});
const apiError = (status: number, code: string, field: string | null = null) => ({
  kind: "Api",
  status,
  errors: [{ field, code, message: "server text must stay hidden" }],
});

function installIPC(handler: (command: string, args: Payload) => unknown) {
  mockIPC((command, payload) => handler(command, (payload ?? {}) as Payload));
}

function signedOut(handler: (command: string, args: Payload) => unknown) {
  installIPC((command, args) => {
    if (command === "session_state") return "signed_out";
    return handler(command, args);
  });
}

function signedIn(handler: (command: string, args: Payload) => unknown, permissions: string[] = [], role = "user") {
  installIPC((command, args) => {
    if (command === "session_state") return "signed_in";
    if (command === "api_request" && args.path === "/api/auth/me") return envelope(profile(permissions, role));
    return handler(command, args);
  });
}

afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
});

describe("desktop screens", () => {
  it("ticks the visible overview update age", () => {
    const updatedAt = Date.UTC(2027, 0, 1, 0, 0, 0);
    vi.useFakeTimers();
    vi.setSystemTime(updatedAt);
    render(<DataTimestamp updatedAt={updatedAt} />);
    expect(screen.getByText("Diperbarui 0 detik lalu")).toBeTruthy();
    act(() => vi.advanceTimersByTime(10_000));
    expect(screen.getByText("Diperbarui 10 detik lalu")).toBeTruthy();
  });

  it("keeps the last update time and tells the user to wait after a 429", () => {
    render(<DataTimestamp updatedAt={Date.now()} error={new AppError("api", 429)} />);
    const notice = screen.getByRole("status");
    expect(notice.textContent).toContain("Data terakhir pukul");
    expect(notice.textContent).toContain("Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.");
  });

  it("dates the last fetch when it was on a different local day", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2027, 0, 2, 8));
    const error = new AppError("offline");
    const view = render(<DataTimestamp updatedAt={new Date(2027, 0, 1, 6, 39).valueOf()} error={error} />);
    expect(screen.getByRole("status").textContent).toContain("1 Jan 2027");
    view.rerender(<DataTimestamp updatedAt={new Date(2027, 0, 2, 6, 39).valueOf()} error={error} />);
    expect(screen.getByRole("status").textContent).toContain("Data terakhir pukul 06.39");
  });

  it("distinguishes a checked pending service from a service awaiting its first check", async () => {
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (String(args.path).startsWith("/api/machines?")) return page([machine()]);
      if (String(args.path).startsWith("/api/monitors?")) return page([
        monitor({ id: "checked", name: "Checked", state: "pending" }),
        monitor({ id: "new", name: "New", state: "pending", last_checked_at: null }),
      ]);
      throw new Error(`Unexpected path: ${String(args.path)}`);
    });
    render(<App />);
    await screen.findByRole("button", { name: "Checked" });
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
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path.startsWith("/api/monitors?")) return page([healthy, pending, stale, noResponse, ...(outage ? [monitor()] : [])]);
      if (path === "/api/monitors/stale") return envelope({ ...stale, uptime: { day: null, week: null, month: null } });
      if (path.startsWith("/api/monitors/stale/")) return page([], 1, false, 20);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    expect(await screen.findByText("2 layanan tidak pasti")).toBeTruthy();
    expect(screen.queryByText("Tidak ada layanan mati")).toBeNull();
    expect(serviceRows()).toEqual(["No response: Tidak pasti", "Stale: Tidak pasti", "Pending: Menunggu hasil cek", "Healthy: Hidup"]);
    outage = true;
    await user.click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText("1 layanan mati")).toBeTruthy();
    expect(serviceRows()[0]).toBe("API: Mati");
    expect(screen.getByText("2 layanan tidak pasti")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "VPS Utama" }));
    await screen.findByRole("button", { name: "Stale" });
    expect(serviceRows()).toEqual(["API: Mati", "No response: Tidak pasti", "Stale: Tidak pasti", "Pending: Menunggu hasil cek", "Healthy: Hidup"]);
    await user.click(screen.getByRole("button", { name: "Stale" }));
    expect(await screen.findByRole("heading", { name: "Stale" })).toBeTruthy();
    expect(screen.getByText("Tidak pasti")).toBeTruthy();
  });

  it("shows login errors in Indonesian and keeps the submitted address", async () => {
    const user = userEvent.setup();
    signedOut((command) => {
      if (command === "login") throw apiError(401, "invalid_credentials");
      throw new Error(`Unexpected command: ${command}`);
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
    ["Offline keeps the login page and says the server cannot be reached", { kind: "Offline" }, "Server tidak bisa dihubungi"],
  ])("%s", async (_title, failure, expected) => {
    const user = userEvent.setup();
    signedOut((command) => {
      if (command === "login") throw failure;
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "WrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByText(expected)).toBeTruthy();
    expect(screen.getByLabelText("Email")).toHaveProperty("value", "rani@example.test");
  });

  it("disables the login button while the command is pending", async () => {
    const user = userEvent.setup();
    let finishLogin: (() => void) | undefined;
    signedOut((command) => {
      if (command === "login") return new Promise<void>((resolve) => { finishLogin = resolve; });
      throw new Error(`Unexpected command: ${command}`);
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
    signedOut((command) => {
      if (command === "login") { calls += 1; return new Promise<void>((resolve) => { finishLogin = resolve; }); }
      throw new Error(`Unexpected command: ${command}`);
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
    installIPC((command, args) => {
      if (command === "session_state") return isSignedIn ? "signed_in" : "signed_out";
      if (command === "login") { isSignedIn = true; return null; }
      if (command === "api_request" && args.path === "/api/auth/me") return envelope(profile());
      if (command === "api_request" && (String(args.path).startsWith("/api/machines?") || String(args.path).startsWith("/api/monitors?"))) return page([]);
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByRole("heading", { name: "Ringkasan" })).toBeTruthy();
  });

  it("puts down services first and treats a new service as waiting for its first check", async () => {
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (args.path === "/api/machines?page=1&limit=100") return page([machine()]);
      if (args.path === "/api/monitors?page=1&limit=100") {
        return page([
          monitor({ id: "44444444-4444-4444-8444-444444444444", name: "Hidup", state: "up", down_since: null, last_latency_ms: 81, uptime_24h: 100 }),
          monitor({ id: "55555555-5555-4555-8555-555555555555", name: "Menunggu", state: "up", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null }),
          monitor(),
        ]);
      }
      throw new Error(`Unexpected path: ${String(args.path)}`);
    });
    render(<App />);
    const down = await screen.findByRole("row", { name: /Mati API/ });
    expect(down).toBeTruthy();
    const rows = serviceRows();
    expect(rows).toEqual(["API: Mati", "Menunggu: Menunggu cek pertama", "Hidup: Hidup"]);
    expect(screen.getByText("1 layanan mati")).toBeTruthy();
    expect(within(down).getAllByRole("cell")[2].textContent).toMatch(/\d+ (hari|jam|menit)|kurang dari/);
    const alive = within(screen.getByRole("row", { name: /Hidup Hidup/ })).getAllByRole("cell").slice(3);
    expect(alive.map((cell) => cell.textContent)).toEqual(["81 ms", "100%"]);
  });

  it("shows outages first, then sorts servers by name and keeps that order in server details", async () => {
    const user = userEvent.setup();
    const healthyMachine = { ...machine("33333333-3333-4333-8333-333333333333"), name: "Aman" };
    const outageMachine = { ...machine("44444444-4444-4444-8444-444444444444"), name: "Down" };
    const service = (id: string, serverId: string, name: string, state: "up" | "down") => monitor({ id, machine_id: serverId, name, state, last_checked_at: "2026-12-31T03:01:00Z", down_since: state === "down" ? "2026-12-31T03:00:00Z" : null });
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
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
    const groups = await screen.findAllByRole("region");
    const machineGroups = groups.filter((node) => node.classList.contains("machine-group"));
    expect(machineGroups.map((node) => node.textContent?.includes("Down") ? "Down" : "Aman")).toEqual(["Down", "Aman"]);
    const rows = serviceRows(within(machineGroups[0]));
    expect(rows).toEqual(["Able down: Mati", "Zulu down: Mati"]);
    await user.click(within(machineGroups[0]).getByRole("button", { name: "Down" }));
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

  it("keeps the old overview on Offline and labels its last update", async () => {
    let offline = false;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (String(args.path).startsWith("/api/machines?")) return page([machine()]);
      if (String(args.path).startsWith("/api/monitors?")) return offline ? Promise.reject({ kind: "Offline" }) : page([monitor()]);
      throw new Error(`Unexpected path: ${String(args.path)}`);
    });
    render(<App />);
    expect(await screen.findByText("API")).toBeTruthy();
    offline = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Data terakhir pukul/)).toBeTruthy();
    expect(screen.getByText("API")).toBeTruthy();
  });

  it("does not show a partial overview when one first-load list fails", async () => {
    signedIn((command, args) => {
      if (command === "api_request" && String(args.path).startsWith("/api/machines?")) return page([machine()]);
      if (command === "api_request" && String(args.path).startsWith("/api/monitors?")) throw { kind: "Api", status: 503, errors: [] };
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    expect(await screen.findByRole("button", { name: "Coba lagi" })).toBeTruthy();
    expect(screen.getByText("Data tidak bisa dimuat.")).toBeTruthy();
    expect(screen.queryByText("VPS Utama")).toBeNull();
    expect(screen.queryByText("Tidak ada layanan mati")).toBeNull();
  });

  it("labels any failed refresh that leaves cached data on screen", async () => {
    let fail = false;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (String(args.path).startsWith("/api/machines?")) return page([machine()]);
      if (String(args.path).startsWith("/api/monitors?")) return fail ? Promise.reject({ kind: "Api", status: 503, errors: [] }) : page([monitor()]);
      throw new Error(`Unexpected path: ${String(args.path)}`);
    });
    render(<App />);
    expect(await screen.findByText("API")).toBeTruthy();
    fail = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Data terakhir pukul/)).toBeTruthy();
    expect(screen.getByText(/Data tidak dapat diperbarui/)).toBeTruthy();
    expect(screen.getByText("API")).toBeTruthy();
  });

  it("shows a retry screen on the first Offline load without signing out", async () => {
    signedIn((command, args) => {
      if (command === "api_request" && (String(args.path).startsWith("/api/machines?") || String(args.path).startsWith("/api/monitors?"))) return Promise.reject({ kind: "Offline" });
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    expect(await screen.findByText("Server tidak bisa dihubungi")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Coba lagi" })).toBeTruthy();
    expect(screen.queryByLabelText("Email")).toBeNull();
  });

  it("keeps form values and links translated API errors to their fields", async () => {
    const user = userEvent.setup();
    signedIn((command, args) => {
      if (command === "api_request" && args.method === "POST" && args.path === "/api/machines") {
        throw apiError(400, "too_long", "name");
      }
      throw new Error(`Unexpected command: ${command}`);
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
    signedIn((command, args) => {
      if (command === "api_request" && String(args.path).startsWith("/api/machines?")) return page([record]);
      if (command === "api_request" && String(args.path).startsWith("/api/monitors?")) return page([monitor(), monitor({ id: "66666666-6666-4666-8666-666666666666", name: "Lain" })]);
      if (command === "api_request" && args.path === `/api/machines/${machineId}`) return envelope(record);
      throw new Error(`Unexpected request: ${String(args.method)} ${String(args.path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    expect(within(dialog).getByText("Server VPS Utama dan 3 layanan akan dihapus.")).toBeTruthy();
  });

  it("uses the server's complete service count and disables deletion when that count is stale", async () => {
    const user = userEvent.setup();
    const record = { ...machine(), monitors: { up: 2, down: 1, pending: 3, paused: 4 } };
    let failMachine = false;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (String(args.path).startsWith("/api/machines?")) return page([record]);
      if (String(args.path).startsWith("/api/monitors?")) return page([monitor()]);
      if (args.path === `/api/machines/${machineId}`) return failMachine ? Promise.reject({ kind: "Offline" }) : envelope(record);
      return envelope(undefined);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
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
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/machines/${machineId}` && args.method === "GET") {
        if (missing) throw apiError(404, "not_found");
        return envelope(machine());
      }
      if (path === `/api/machines/${machineId}` && args.method === "DELETE") throw apiError(404, "not_found");
      return envelope(undefined);
    });
    render(<App />);
    missing = true;
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
    expect(await screen.findByText("Server tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Ringkasan" })).toBeTruthy();
    missing = false;
    await user.click(screen.getByRole("button", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    await user.click(within(dialog).getByRole("button", { name: "Hapus server" }));
    expect(await screen.findByText("Server tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Ringkasan" })).toBeTruthy();
  });

  it("returns to the server or overview when a service disappears", async () => {
    const user = userEvent.setup();
    let missing = false;
    let deleteMissing = false;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && !path.includes("machine_id")) return page([monitor()]);
      if (path.includes("machine_id=")) return page([monitor()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}` && args.method === "DELETE" && deleteMissing) throw apiError(404, "not_found");
      if (path === `/api/monitors/${monitorId}` && args.method === "GET") {
        if (missing) throw apiError(404, "not_found");
        return envelope({ ...monitor(), uptime: { day: 98, week: 98, month: 98 } });
      }
      return envelope(undefined);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
    missing = true;
    await user.click(await screen.findByRole("button", { name: "API" }));
    expect(await screen.findByText("Layanan tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "VPS Utama" })).toBeTruthy();
    missing = false;
    deleteMissing = true;
    await user.click(screen.getByRole("button", { name: "API" }));
    await user.click(await screen.findByRole("button", { name: "Hapus layanan" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus layanan" });
    await user.click(within(dialog).getByRole("button", { name: "Hapus layanan" }));
    expect(await screen.findByText("Layanan tidak lagi tersedia.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "VPS Utama" })).toBeTruthy();
  });

  it("shows uncertain checks without a fake reason and ended incidents as Selesai", async () => {
    const user = userEvent.setup();
    const incident = { id: "99999999-9999-4999-8999-999999999999", started_at: "2026-12-31T03:00:00Z", ended_at: "2026-12-31T03:05:00Z", error_kind: "status", status_code: 500 };
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && args.method === "GET") return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 98.21, week: 98.2, month: 98.2 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) return page([
        { checked_at: "2026-12-31T03:04:00Z", outcome: "unknown", status_code: null, latency_ms: null, error_kind: null },
        { checked_at: "2026-12-31T03:03:00Z", outcome: "up", status_code: 200, latency_ms: 8, error_kind: null },
      ], 1, true, 20);
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([incident], 1, false, 20);
      throw new Error(`Unexpected path: ${path}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "API" }));
    const checks = await screen.findByRole("region", { name: "Hasil cek" });
    expect(within(checks).getAllByText("Tidak pasti")).toHaveLength(2);
    expect(within(checks).queryByText("Pemeriksaan gagal.")).toBeNull();
    const incidents = screen.getByRole("region", { name: "Riwayat gangguan" });
    expect(within(incidents).getByText("Selesai")).toBeTruthy();
    expect(within(incidents).queryByText("Hidup")).toBeNull();
    expect(screen.getAllByText("98,21%")).toHaveLength(1);
    expect(screen.getByText("Cek terakhir")).toBeTruthy();
  });

  it("deduplicates history after a new check shifts the next page and blocks a second fetch", async () => {
    const user = userEvent.setup();
    const overlapCheck = { checked_at: "2026-12-31T02:59:00Z", outcome: "up", status_code: 200, latency_ms: 7, error_kind: null };
    const olderCheck = { ...overlapCheck, checked_at: "2026-12-31T02:58:00Z", latency_ms: 6 };
    let pageTwoCalls = 0;
    let finishPageTwo: ((value: unknown) => void) | undefined;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && args.method === "GET") return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 99, week: 99, month: 99 } });
      if (path === `/api/machines/${machineId}`) return envelope(machine());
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
    await user.click(await screen.findByRole("button", { name: "API" }));
    const checks = await screen.findByRole("region", { name: "Hasil cek" });
    await user.click(within(checks).getByRole("button", { name: "Muat lagi" }));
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
    expect(within(incidents).getAllByText("500")).toHaveLength(1);
  });

  it("routes superadmins with empty permissions to the user list", async () => {
    signedIn((command, args) => {
      if (command === "api_request" && args.path === "/api/users?page=1&limit=100") return page([]);
      if (command === "api_request" && (String(args.path).startsWith("/api/machines?") || String(args.path).startsWith("/api/monitors?"))) return page([]);
      throw new Error(`Unexpected command: ${command}`);
    }, [], "superadmin");
    render(<App />);
    await screen.findByRole("heading", { name: "Ringkasan" });
    expect(screen.getByRole("button", { name: "Pengguna" })).toBeTruthy();
    await userEvent.setup().click(screen.getByRole("button", { name: "Pengguna" }));
    expect(await screen.findByRole("heading", { name: "Undang pengguna" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Undang pengguna" })).toBeTruthy();
  });

  it("recovers from an unreadable saved session without silently treating it as signed out", async () => {
    let calls = 0;
    installIPC((command) => {
      if (command === "session_state") { calls += 1; throw { kind: "Internal" }; }
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    expect(await screen.findByText("Sesi tersimpan tidak bisa dibaca.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Coba lagi" })).toBeTruthy();
    await userEvent.setup().click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByLabelText("Email")).toBeTruthy();
    expect(calls).toBe(1);
  });

  it("shows password rules beside the new password field", async () => {
    const user = userEvent.setup();
    signedIn((command, args) => {
      if (command === "api_request" && args.path === "/api/auth/sessions") return envelope([]);
      throw new Error(`Unexpected command: ${command}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Akun" }));
    const password = await screen.findByLabelText("Password baru");
    const hint = screen.getByText(/Gunakan 8–64 karakter/);
    expect(password.getAttribute("aria-describedby")).toContain(hint.id);
    expect(screen.getByText(/Tambahkan sedikitnya satu huruf kecil/)).toBeTruthy();
    expect(screen.getByText(/Jangan gunakan nama lengkap/)).toBeTruthy();
  });

  it("keeps dialog cancellation available after idle and restores focus to its opener", async () => {
    const user = userEvent.setup();
    signedIn((command, args) => {
      if (command === "api_request" && (String(args.path).startsWith("/api/machines?") || String(args.path).startsWith("/api/monitors?"))) return page([]);
      throw new Error(`Unexpected command: ${command}`);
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
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (String(args.path).startsWith("/api/machines?")) return page([]);
      if (String(args.path).startsWith("/api/monitors?")) return page([]);
      if (args.method === "POST" && args.path === "/api/machines") {
        createCalls += 1;
        return new Promise((resolve) => { finishCreate = resolve; });
      }
      if (args.path === `/api/machines/${machineId}`) return envelope({ ...machine(), name: "VPS Baru" });
      throw new Error(`Unexpected request: ${String(args.method)} ${String(args.path)}`);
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

  it("validates expected status as an integer from 100 through 599", async () => {
    const user = userEvent.setup();
    let createCalls = 0;
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && args.method === "GET") return page([]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (args.method === "POST" && path === "/api/monitors") { createCalls += 1; return envelope(monitor(), 201); }
      throw new Error(`Unexpected request: ${command} ${String(args.path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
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
    signedIn((command, args) => {
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path.startsWith("/api/monitors?") && args.method === "GET") return page([]);
      if (path === `/api/machines/${machineId}` && args.method === "GET") return envelope(machine());
      if (path === "/api/monitors" && args.method === "POST") {
        createdBody = args.body as Payload;
        currentMonitor = monitor({ name: String(createdBody.name), url: String(createdBody.url), machine_id: String(createdBody.machine_id), state: "pending", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null });
        return envelope(currentMonitor, 201);
      }
      if (path === `/api/monitors/${monitorId}` && args.method === "GET") return detail();
      if (path === `/api/monitors/${monitorId}` && args.method === "PUT") {
        currentMonitor = { ...currentMonitor, ...(args.body as Partial<Monitor>) };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/pause` && args.method === "POST") {
        currentMonitor = { ...currentMonitor, paused: true };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/resume` && args.method === "POST") {
        currentMonitor = { ...currentMonitor, paused: false };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) { checkReads += 1; return page([{ checked_at: "2026-12-31T03:00:00Z", outcome: "down", status_code: 500, latency_ms: 8, error_kind: "status" }], 1, true, 20); }
      if (path === `/api/monitors/${monitorId}/checks?page=2&limit=20`) return page([{ checked_at: "2026-12-31T02:59:00Z", outcome: "up", status_code: 200, latency_ms: 7, error_kind: null }], 2, false, 20);
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) { incidentReads += 1; return page([], 1, false, 20); }
      if (args.method === "DELETE" && path === `/api/monitors/${monitorId}`) return envelope(undefined);
      throw new Error(`Unexpected request: ${String(args.method)} ${path}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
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
    expect(screen.getByText("Jeda")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Lanjutkan" }));
    expect(await screen.findByRole("button", { name: "Jeda" })).toBeTruthy();
    expect(screen.getByText("Menunggu cek pertama")).toBeTruthy();
    await waitFor(() => expect(checkReads).toBeGreaterThan(1));
    await waitFor(() => expect(incidentReads).toBeGreaterThan(1));
    await user.click(screen.getByRole("button", { name: "Ubah layanan" }));
    const edit = await screen.findByRole("dialog", { name: "Ubah layanan" });
    const name = within(edit).getByLabelText("Nama layanan");
    await user.clear(name);
    await user.type(name, "API baru");
    await user.click(within(edit).getByRole("button", { name: "Simpan layanan" }));
    expect(await screen.findByRole("heading", { name: "API baru" })).toBeTruthy();
    await waitFor(() => expect(checkReads).toBeGreaterThan(2));
    await waitFor(() => expect(incidentReads).toBeGreaterThan(2));
    const checksSection = screen.getByRole("region", { name: "Hasil cek" });
    expect(within(checksSection).getByText("Status HTTP tidak sesuai.")).toBeTruthy();
    await user.click(within(checksSection).getByRole("button", { name: "Muat lagi" }));
    expect(await within(checksSection).findByText("7 ms")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Hapus layanan" }));
    const deleteDialog = await screen.findByRole("dialog", { name: "Hapus layanan" });
    await user.click(within(deleteDialog).getByRole("button", { name: "Hapus layanan" }));
    expect(await screen.findByRole("heading", { name: "VPS Utama" })).toBeTruthy();
  });

  it("offers invitation resend after success", async () => {
    const user = userEvent.setup();
    signedIn((command, args) => {
      if (command === "api_request" && args.path === "/api/users?page=1&limit=100") return page([]);
      if (command === "invite_user") return null;
      if (command === "forgot_password") return null;
      throw new Error(`Unexpected command: ${command}`);
    }, ["users:list", "users:create"]);
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Pengguna" }));
    await user.type(await screen.findByLabelText("Nama pengguna"), "Bima");
    await user.type(screen.getByLabelText("Email pengguna"), "bima@example.test");
    await user.click(screen.getByRole("button", { name: "Undang pengguna" }));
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
    signedIn((command, args) => {
      if (command === "api_request" && String(args.path).startsWith("/api/users?")) { userListCalls += 1; return page([]); }
      if (command === "invite_user") {
        inviteCalls += 1;
        expect(args).toMatchObject({ name: "Bima", email: "bima@example.test" });
        throw apiError(502, "invite_mail_failed");
      }
      if (command === "forgot_password") {
        resendCalls += 1;
        resendEmails.push(String(args.email));
        if (resendCalls === 1) throw apiError(429, "too_many_requests");
        return null;
      }
      throw new Error(`Unexpected command: ${command}`);
    }, ["users:list", "users:create"]);
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Pengguna" }));
    await user.type(await screen.findByLabelText("Nama pengguna"), "Bima");
    await user.type(screen.getByLabelText("Email pengguna"), "bima@example.test");
    await user.click(screen.getByRole("button", { name: "Undang pengguna" }));
    expect(await screen.findByText(/Akun sudah dibuat/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Undang pengguna" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(await screen.findByText("Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.")).toBeTruthy();
    expect(inviteCalls).toBe(1);
    expect(resendCalls).toBe(1);
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(await screen.findAllByText("Email undangan diminta")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Undang pengguna" })).toBeNull();
    expect(resendEmails).toEqual(["bima@example.test", "bima@example.test"]);
    expect(userListCalls).toBeGreaterThan(1);
    const email = screen.getByLabelText("Email pengguna");
    await user.clear(email);
    await user.type(email, "bima-baru@example.test");
    expect(screen.getByRole("button", { name: "Undang pengguna" })).toBeTruthy();
  });

  it("hides Pengguna when the profile has no users permission", async () => {
    signedIn(() => page([]));
    render(<App />);
    await screen.findByRole("heading", { name: "Ringkasan" });
    expect(screen.queryByRole("button", { name: "Pengguna" })).toBeNull();
  });

  it("changes the password, ends sessions, and ends the current session at login", async () => {
    const user = userEvent.setup();
    const currentSession = { id: "77777777-7777-4777-8777-777777777777", ip: "127.0.0.1", user_agent: "Keelwatch", login_at: "2026-12-31T03:00:00Z", last_activity: "2026-12-31T03:01:00Z", current: true };
    const oldSession = { ...currentSession, id: "88888888-8888-4888-8888-888888888888", user_agent: "Other device", current: false };
    let remaining = [currentSession, oldSession];
    const calls: string[] = [];
    signedIn((command, args) => {
      if (command === "logout") { calls.push("logout"); return null; }
      if (command === "change_password") {
        calls.push("change_password");
        expect(args).toMatchObject({ currentPassword: "OldPass#9", newPassword: "NewPass#8" });
        return null;
      }
      if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
      if (args.path === "/api/auth/sessions" && args.method === "GET") return envelope(remaining);
      if (args.path === "/api/auth/sessions" && args.method === "DELETE") {
        calls.push("end_others");
        remaining = [currentSession];
        return envelope(undefined);
      }
      if (args.path === `/api/auth/sessions/${currentSession.id}` && args.method === "DELETE") {
        calls.push("end_current");
        remaining = [];
        return envelope(undefined);
      }
      throw new Error(`Unexpected request: ${String(args.method)} ${String(args.path)}`);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Akun" }));
    await user.type(await screen.findByLabelText("Password saat ini"), "OldPass#9");
    await user.type(screen.getByLabelText("Password baru"), "NewPass#8");
    await user.click(screen.getByRole("button", { name: "Simpan password" }));
    await waitFor(() => expect(screen.getByLabelText("Password saat ini")).toHaveProperty("value", ""));
    expect(screen.getByLabelText("Password baru")).toHaveProperty("value", "");
    await user.click(screen.getByRole("button", { name: "Akhiri sesi lain" }));
    await waitFor(() => expect(calls).toContain("end_others"));
    await user.click(screen.getByRole("button", { name: "Akhiri sesi" }));
    const dialog = await screen.findByRole("dialog", { name: "Akhiri sesi" });
    await user.click(within(dialog).getByRole("button", { name: "Akhiri sesi" }));
    expect(await screen.findByLabelText("Email")).toBeTruthy();
    expect(calls).toEqual(["change_password", "end_others", "end_current", "logout"]);
  });

  it("returns to login when signed out and removes the previous account's data", async () => {
    const user = userEvent.setup();
    let signedOutNow = false;
    let newAccount = false;
    installIPC((command, args) => {
      if (command === "session_state") return signedOutNow ? "signed_out" : "signed_in";
      if (command === "api_request" && args.path === "/api/auth/me") return envelope({ ...profile(), name: newAccount ? "Bima" : "Rani" });
      if (command === "api_request" && String(args.path).startsWith("/api/machines?")) return page(newAccount ? [{ ...machine("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"), name: "Server Bima" }] : [machine()]);
      if (command === "api_request" && String(args.path).startsWith("/api/monitors?")) {
        return page(newAccount ? [monitor({ id: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", machine_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", name: "Layanan Bima", state: "up" })] : [monitor()]);
      }
      if (command === "api_request" && args.path === `/api/machines/${machineId}`) {
        if (!signedOutNow) return envelope(machine());
        throw { kind: "SignedOut" };
      }
      if (command === "login") {
        signedOutNow = false;
        newAccount = true;
        return null;
      }
      return page([]);
    });
    render(<App />);
    expect(await screen.findByText("VPS Utama")).toBeTruthy();
    signedOutNow = true;
    await user.click(screen.getByRole("button", { name: "VPS Utama" }));
    await screen.findByLabelText("Email");
    expect(screen.queryByText("VPS Utama")).toBeNull();
    await user.type(screen.getByLabelText("Email"), "bima@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByText("Layanan Bima")).toBeTruthy();
    expect(screen.queryByText("API")).toBeNull();
    expect(screen.getByText("Bima")).toBeTruthy();
  });
});

describe("failed lists", () => {
  it("does not claim that a server or service has no data when loading it failed", async () => {
    const user = userEvent.setup();
    signedIn((command, args) => {
      if (command !== "api_request") return undefined;
      const path = String(args.path);
      if (path.startsWith("/api/machines?")) return page([machine()]);
      if (path === `/api/machines/${machineId}`) return envelope(machine());
      if (path.startsWith("/api/monitors?machine_id=")) return Promise.reject(apiError(500, "internal_server_error"));
      if (path.startsWith("/api/monitors?")) return page([monitor()]);
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...monitor(), uptime: { day: 98.2, week: null, month: null } });
      return Promise.reject(apiError(500, "internal_server_error"));
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
    await screen.findByText("Permintaan gagal. Coba lagi.");
    expect(screen.queryByText(/Belum ada layanan/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Kembali ke ringkasan" }));
    await user.click(await screen.findByRole("button", { name: "API" }));
    await waitFor(() => expect(screen.getAllByText("Permintaan gagal. Coba lagi.")).toHaveLength(2));
    expect(screen.queryByText("Belum ada hasil cek.")).toBeNull();
    expect(screen.queryByText("Belum ada gangguan.")).toBeNull();
  });

  it("names every column of the service list", async () => {
    signedIn((command, args) => command === "api_request" && String(args.path).startsWith("/api/machines?") ? page([machine()]) : page([monitor()]));
    render(<App />);
    await screen.findByRole("button", { name: "API" });
    for (const name of ["Status", "Layanan", "Lama mati", "Waktu jawab", "Hidup 24 jam"]) {
      expect(screen.getByRole("columnheader", { name })).toBeTruthy();
    }
  });
});
