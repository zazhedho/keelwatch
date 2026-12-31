import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";

import { App } from "./App";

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
  last_latency_ms: number | null;
  uptime_24h: number | null;
  created_at: string;
  updated_at: string;
};

const machineId = "11111111-1111-4111-8111-111111111111";
const monitorId = "22222222-2222-4222-8222-222222222222";
const profile = (permissions: string[] = []) => ({
  id: "33333333-3333-4333-8333-333333333333",
  name: "Rani",
  email: "rani@example.test",
  role: "user",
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
  last_latency_ms: null,
  uptime_24h: 98.2,
  created_at: "2026-12-31T03:00:00Z",
  updated_at: "2026-12-31T03:00:00Z",
  ...overrides,
});
const page = <T,>(data: T[], current_page = 1, next_page = false) => ({
  data,
  total_data: data.length,
  total_pages: next_page ? current_page + 1 : current_page,
  current_page,
  next_page,
  prev_page: current_page > 1,
  limit: 100,
});
const envelope = <T,>(data: T) => ({ code: 200, status: true, message: "success", data });
const apiError = (status: number, code: string, field: string | null = null) => ({
  kind: "api",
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

function signedIn(handler: (command: string, args: Payload) => unknown, permissions: string[] = []) {
  installIPC((command, args) => {
    if (command === "session_state") return "signed_in";
    if (command === "api_request" && args.path === "/api/auth/me") return envelope(profile(permissions));
    return handler(command, args);
  });
}

afterEach(() => {
  cleanup();
  clearMocks();
});

describe("desktop screens", () => {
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
    ["Offline keeps the login page and says the server cannot be reached", { kind: "offline" }, "Server tidak bisa dihubungi"],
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

  it("opens the overview after a successful login", async () => {
    const user = userEvent.setup();
    let isSignedIn = false;
    installIPC((command, args) => {
      if (command === "session_state") return isSignedIn ? "signed_in" : "signed_out";
      if (command === "login") { isSignedIn = true; return undefined; }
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
    const down = await screen.findByRole("article", { name: "Layanan API: Mati" });
    expect(down).toBeTruthy();
    const rows = screen.getAllByRole("article").map((row) => row.getAttribute("aria-label"));
    expect(rows).toEqual(["Layanan API: Mati", "Layanan Menunggu: Menunggu cek pertama", "Layanan Hidup: Hidup"]);
    expect(screen.getByText("1 layanan mati")).toBeTruthy();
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
      if (String(args.path).startsWith("/api/monitors?")) return offline ? Promise.reject({ kind: "offline" }) : page([monitor()]);
      throw new Error(`Unexpected path: ${String(args.path)}`);
    });
    render(<App />);
    expect(await screen.findByText("API")).toBeTruthy();
    offline = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Perbarui" }));
    expect(await screen.findByText(/Data terakhir pukul/)).toBeTruthy();
    expect(screen.getByText("API")).toBeTruthy();
  });

  it("shows a retry screen on the first Offline load without signing out", async () => {
    signedIn((command, args) => {
      if (command === "api_request" && (String(args.path).startsWith("/api/machines?") || String(args.path).startsWith("/api/monitors?"))) return Promise.reject({ kind: "offline" });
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
    signedIn((command, args) => {
      if (command === "api_request" && String(args.path).startsWith("/api/machines?")) return page([machine()]);
      if (command === "api_request" && String(args.path).startsWith("/api/monitors?")) return page([monitor(), monitor({ id: "66666666-6666-4666-8666-666666666666", name: "Lain" })]);
      if (command === "api_request" && args.path === `/api/machines/${machineId}`) return envelope(machine());
      return envelope([]);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "VPS Utama" }));
    await user.click(await screen.findByRole("button", { name: "Hapus server" }));
    const dialog = await screen.findByRole("dialog", { name: "Hapus server" });
    expect(within(dialog).getByText("Server VPS Utama dan 2 layanan akan dihapus.")).toBeTruthy();
  });

  it("adds a service, pauses it, resumes it, pages checks, and deletes it", async () => {
    const user = userEvent.setup();
    let currentMonitor = monitor({ state: "pending", down_since: null, last_checked_at: null, last_latency_ms: null, uptime_24h: null });
    let createdBody: Payload | undefined;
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
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}` && args.method === "GET") return detail();
      if (path === `/api/monitors/${monitorId}/pause` && args.method === "POST") {
        currentMonitor = { ...currentMonitor, paused: true };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/resume` && args.method === "POST") {
        currentMonitor = { ...currentMonitor, paused: false };
        return envelope(currentMonitor);
      }
      if (path === `/api/monitors/${monitorId}/checks?page=1&limit=20`) return { ...page([{ checked_at: "2026-12-31T03:00:00Z", outcome: "down", status_code: 500, latency_ms: 8, error_kind: "status" }]), next_page: true };
      if (path === `/api/monitors/${monitorId}/checks?page=2&limit=20`) return page([{ checked_at: "2026-12-31T02:59:00Z", outcome: "up", status_code: 200, latency_ms: 7, error_kind: null }], 2);
      if (path === `/api/monitors/${monitorId}/incidents?page=1&limit=20`) return page([]);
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
      if (command === "invite_user") return undefined;
      if (command === "forgot_password") return undefined;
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
    signedIn((command, args) => {
      if (command === "api_request" && String(args.path).startsWith("/api/users?")) return page([]);
      if (command === "invite_user") {
        inviteCalls += 1;
        throw apiError(502, "invite_mail_failed");
      }
      if (command === "forgot_password") { resendCalls += 1; return undefined; }
      throw new Error(`Unexpected command: ${command}`);
    }, ["users:list", "users:create"]);
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Pengguna" }));
    await user.type(await screen.findByLabelText("Nama pengguna"), "Bima");
    await user.type(screen.getByLabelText("Email pengguna"), "bima@example.test");
    await user.click(screen.getByRole("button", { name: "Undang pengguna" }));
    expect(await screen.findByText("Akun sudah ada. Email undangan belum diminta.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Undang pengguna" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Kirim ulang" }));
    expect(inviteCalls).toBe(1);
    expect(resendCalls).toBe(1);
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
      if (command === "logout") { calls.push("logout"); return undefined; }
      if (command === "change_password") {
        calls.push("change_password");
        expect(args).toMatchObject({ currentPassword: "OldPass#9", newPassword: "NewPass#8" });
        return undefined;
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
      if (command === "api_request" && String(args.path).startsWith("/api/machines?")) return page(newAccount ? [] : [machine()]);
      if (command === "api_request" && String(args.path).startsWith("/api/monitors?")) {
        return page([monitor()]);
      }
      if (command === "api_request" && args.path === `/api/machines/${machineId}`) {
        if (!signedOutNow) return envelope(machine());
        throw { kind: "signed_out" };
      }
      if (command === "login") {
        signedOutNow = false;
        newAccount = true;
        return undefined;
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
    expect(await screen.findByText("Belum ada server")).toBeTruthy();
    expect(screen.getByText("Bima")).toBeTruthy();
  });
});
