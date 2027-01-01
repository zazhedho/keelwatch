import { screen, within } from "@testing-library/react";

export type Payload = Record<string, unknown>;
export type Machine = {
  id: string;
  name: string;
  note: string;
  monitors: { up: number; down: number; pending: number; paused: number };
  created_at: string;
  updated_at: string;
};
export type Monitor = {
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
  history?: string[];
  down_error_kind?: string | null;
  down_status_code?: number | null;
  created_at: string;
  updated_at: string;
};

export const machineId = "11111111-1111-4111-8111-111111111111";
export const monitorId = "22222222-2222-4222-8222-222222222222";
export const profile = (permissions: string[] = [], role = "user") => ({
  id: "33333333-3333-4333-8333-333333333333",
  name: "Rani",
  email: "rani@example.test",
  role,
  permissions,
});
export const machine = (id = machineId): Machine => ({
  id,
  name: "VPS Utama",
  note: "Produksi",
  monitors: { up: 0, down: 1, pending: 0, paused: 0 },
  created_at: "2026-12-31T03:00:00Z",
  updated_at: "2026-12-31T03:00:00Z",
});
export const monitor = (overrides: Partial<Monitor> = {}): Monitor => ({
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
// "name: status" for each service, read from the cards.
export const serviceRows = (scope: Pick<typeof screen, "getAllByRole"> = screen) =>
  scope.getAllByRole("listitem").filter((item) => item.classList.contains("service-card"))
    .map((card) => `${within(card).getByRole("button").textContent}: ${card.querySelector(".status b")?.textContent}`);
export const logId = "00000000-0000-4000-8000-000000000000";
export const page = <T,>(data: T[], current_page = 1, next_page = false, limit = 100) => {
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
export const envelope = <T,>(data: T, code = 200) => ({
  log_id: logId,
  code,
  status: true,
  message: "success",
  ...(data === undefined ? {} : { data }),
});
export const apiError = (status: number, code: string, field: string | null = null) => ({
  kind: "Api",
  status,
  errors: [{ field, code, message: "server text must stay hidden" }],
});

export type FetchInput = { method: string; body?: unknown };
export type FetchHandler = (path: string, input: FetchInput) => unknown;
const originalFetch = globalThis.fetch;

function legacyCommand(path: string, method: string, body: unknown): [string, Payload] {
  const requestBody = (body ?? {}) as Payload;
  if (path === "/api/auth/web/login") return ["login", requestBody];
  if (path === "/api/auth/logout") return ["logout", requestBody];
  if (path === "/api/auth/password") return ["change_password", { currentPassword: requestBody.current_password, newPassword: requestBody.new_password }];
  if (path === "/api/auth/password/forgot") return ["forgot_password", requestBody];
  if (path === "/api/users" && method === "POST") return ["invite_user", { name: requestBody.name, email: requestBody.email }];
  return ["api_request", { method, path, ...(body === undefined ? {} : { body }) }];
}

function response(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
}

export function installFetch(handler: FetchHandler) {
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const path = typeof input === "string" ? input : input instanceof URL ? input.pathname : new URL(input.url).pathname;
    const method = init?.method ?? "GET";
    let body: unknown;
    try { body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body; } catch { body = init?.body; }
    try {
      const result = await handler(path, { method, ...(body === undefined ? {} : { body }) });
      if (result instanceof Response) return result;
      return response(result);
    } catch (error) {
      const failure = error as { kind?: string; status?: number; errors?: unknown[] };
      if (failure?.kind === "Api" && typeof failure.status === "number") return response({ error: failure.errors ?? [] }, failure.status);
      if (failure?.kind === "SignedOut") return response({ error: [] }, 401);
      throw error;
    }
  }) as typeof fetch;
}

export function clearFetch() {
  globalThis.fetch = originalFetch;
}

export function installIPC(handler: (command: string, args: Payload) => unknown, sessionProbe = true) {
  installFetch((path, { method, body }) => {
    if (sessionProbe && path === "/api/auth/me") {
      const state = handler("session_state", {});
      if (state === "signed_out") throw { kind: "SignedOut" };
    }
    const [command, args] = legacyCommand(path, method, body);
    const result = handler(command, args);
    return result == null && command !== "api_request" ? envelope(undefined) : result;
  });
}

export function signedOut(handler: (command: string, args: Payload) => unknown) {
  let authenticated = false;
  installIPC((command, args) => {
    if (command === "api_request" && args.path === "/api/auth/me" && !authenticated) throw { kind: "SignedOut" };
    const result = handler(command, args);
    if (command === "login" && result == null) authenticated = true;
    return result;
  }, false);
}

export function signedIn(handler: (command: string, args: Payload) => unknown, permissions: string[] = [], role = "user") {
  installIPC((command, args) => {
    if (command === "api_request" && args.path === "/api/auth/me") return envelope(profile([...permissions], role));
    return handler(command, args);
  }, false);
}
