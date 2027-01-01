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
export const apiError = (status: number, code: string, field: string | null = null) => new Response(JSON.stringify({
  log_id: logId,
  code: status,
  status: false,
  message: "failure",
  error: [{ ...(field === null ? {} : { field }), code, message: "server text must stay hidden" }],
}), { status, headers: { "content-type": "application/json" } });

export type FetchInput = { method: string; body?: Payload };
export type FetchHandler = (path: string, input: FetchInput) => unknown;
const originalFetch = globalThis.fetch;
let unexpectedRequest: Error | undefined;

function response(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
}

export function installFetch(handler: FetchHandler) {
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const path = typeof input === "string" ? input : input instanceof URL ? `${input.pathname}${input.search}` : `${new URL(input.url).pathname}${new URL(input.url).search}`;
    const method = init?.method ?? "GET";
    let body: unknown;
    try { body = typeof init?.body === "string" ? JSON.parse(init.body) : init?.body; } catch { body = init?.body; }
    let result: unknown;
    try {
      result = await handler(path, { method, ...(body === undefined ? {} : { body: body as Payload }) });
    } catch (error) {
      if (error instanceof Response) return error;
      if (error instanceof Error && error.message.startsWith("Unexpected ")) unexpectedRequest = error;
      throw error;
    }
    if (result instanceof Response) return result;
    const value = result == null ? envelope(undefined) : result;
    const status = typeof value === "object" && value !== null ? (value as Record<string, unknown>).code : undefined;
    return response(value, typeof status === "number" ? status : 200);
  }) as typeof fetch;
}

export function clearFetch() {
  globalThis.fetch = originalFetch;
  const failure = unexpectedRequest;
  unexpectedRequest = undefined;
  if (failure) throw failure;
}

export function signedOut(handler: FetchHandler) {
  let authenticated = false;
  installFetch(async (path, input) => {
    if (path === "/api/auth/me" && !authenticated) return apiError(401, "unauthorized");
    let result: unknown;
    try { result = await handler(path, input); } catch (error) {
      if (authenticated && error instanceof Error && (error.message === `Unexpected path: ${path}` || error.message === `Unexpected request: ${input.method} ${path}`)) {
        if (path === "/api/settings") return envelope({ language: localStorage.getItem("keelwatch.language") ?? "en" });
        if (path === "/api/auth/sessions") return envelope([]);
      }
      throw error;
    }
    if (path === "/api/auth/web/login" && !(result instanceof Response && !result.ok)) authenticated = true;
    return result;
  });
}

export function signedIn(handler: FetchHandler, permissions: string[] = [], role = "user") {
  installFetch(async (path, input) => {
    if (path === "/api/auth/me") return envelope(profile([...permissions], role));
    try { return await handler(path, input); } catch (error) {
      if (error instanceof Error && (error.message === `Unexpected path: ${path}` || error.message === `Unexpected request: ${input.method} ${path}`)) {
        if (path === "/api/settings") return envelope({ language: localStorage.getItem("keelwatch.language") ?? "en" });
        if (path === "/api/auth/sessions") return envelope([]);
      }
      throw error;
    }
  });
}
