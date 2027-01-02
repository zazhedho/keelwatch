import { afterEach, describe, expect, it, vi } from "vitest";

import { api } from "./api";

const success = (data?: unknown) => new Response(JSON.stringify({ log_id: "00000000-0000-4000-8000-000000000000", code: 200, status: true, message: "success", ...(data === undefined ? {} : { data }) }), { status: 200 });
const failure = (status: number, code: string) => new Response(JSON.stringify({ log_id: "00000000-0000-4000-8000-000000000000", code: status, status: false, message: "failure", error: [{ code, message: "hidden" }] }), { status });

afterEach(() => vi.unstubAllGlobals());

describe("browser API", () => {
  it("sends cookie requests with same-origin, no-store and no redirects", async () => {
    const fetcher = vi.fn().mockResolvedValue(success());
    vi.stubGlobal("fetch", fetcher);
    await api.request("GET", "/api/machines");
    expect(fetcher).toHaveBeenCalledWith("/api/machines", expect.objectContaining({ credentials: "same-origin", redirect: "error", cache: "no-store" }));
  });

  it.each([new Response("proxy error", { status: 502 }), new Response("unavailable", { status: 503 }), new Response("<html>proxy</html>", { status: 200 })])("maps server and invalid replies to offline", async (reply) => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "offline" });
  });

  it.each([401, 404, 500])("maps a proxy JSON body at %i to offline unless it is a server envelope", async (status) => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: [{ code: "proxy_error" }] }), { status })));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "offline" });
  });

  it("accepts server error envelopes at 404 and 413 and keeps their API field errors", async () => {
    vi.stubGlobal("fetch", vi.fn().mockImplementation(() => Promise.resolve(failure(404, "not_found"))));
    await expect(api.request("GET", "/api/machines/missing")).rejects.toMatchObject({ kind: "api", status: 404, errors: [{ code: "not_found" }] });
    vi.stubGlobal("fetch", vi.fn().mockImplementation(() => Promise.resolve(failure(413, "payload_too_large"))));
    await expect(api.request("POST", "/api/machines", {})).rejects.toMatchObject({ kind: "api", status: 413, errors: [{ code: "payload_too_large" }] });
  });

  it("accepts nginx's 32-hex request id on a rate-limit reply", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response('{"log_id":"c44082e0e6bfc23acb9c2ab45c9f3e8e","code":429,"status":false,"message":"Too many requests","error":[{"code":"too_many_requests","message":"Please wait and try again shortly."}]}', { status: 429 })));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "api", status: 429, errors: [{ code: "too_many_requests" }] });
  });

  it("maps network failures and the 30 second timeout to offline", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("network")));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "offline" });
    vi.spyOn(AbortSignal, "timeout").mockReturnValue(AbortSignal.abort());
    vi.stubGlobal("fetch", vi.fn((_path: string, init: RequestInit) => init.signal?.aborted ? Promise.reject(new DOMException("aborted", "AbortError")) : Promise.resolve(success())));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "offline" });
  });

  it("maps unauthorized normal requests to signed_out, but keeps login failures as API errors", async () => {
    vi.stubGlobal("fetch", vi.fn().mockImplementation(() => Promise.resolve(failure(401, "invalid_credentials"))));
    await expect(api.request("GET", "/api/machines")).rejects.toMatchObject({ kind: "signed_out" });
    await expect(api.login("a@example.test", "bad")).rejects.toMatchObject({ kind: "api", errors: [{ code: "invalid_credentials" }] });
  });

  it("treats unauthorized logout as complete and throws when logout is offline", async () => {
    vi.stubGlobal("fetch", vi.fn().mockImplementation(() => Promise.resolve(failure(401, "signed_out"))));
    await expect(api.logout()).resolves.toBeUndefined();
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("network")));
    await expect(api.logout()).rejects.toMatchObject({ kind: "offline" });
  });

  it("uses /me to resolve sessions and keeps an offline page signed in", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(success({ id: "user" })));
    await expect(api.sessionState()).resolves.toBe("signed_in");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(failure(401, "signed_out")));
    await expect(api.sessionState()).resolves.toBe("signed_out");
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("network")));
    await expect(api.sessionState()).resolves.toBe("signed_in");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(failure(500, "internal_error")));
    await expect(api.sessionState()).resolves.toBe("signed_in");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(failure(429, "too_many_requests")));
    await expect(api.sessionState()).resolves.toBe("signed_in");
  });

  it("maps password change 401 to signed_out", async () => {
    vi.stubGlobal("fetch", vi.fn().mockImplementation(() => Promise.resolve(failure(401, "signed_out"))));
    await expect(api.changePassword("old", "new")).rejects.toMatchObject({ kind: "signed_out" });
  });

  it("retries weak invite passwords up to six accounts and reports mail failure after creation", async () => {
    const fetcher = vi.fn().mockResolvedValueOnce(failure(422, "weak_password")).mockResolvedValueOnce(failure(422, "weak_password")).mockResolvedValueOnce(success()).mockResolvedValueOnce(failure(503, "offline"));
    vi.stubGlobal("fetch", fetcher);
    await expect(api.inviteUser("Abc Xyz", "q1w@example.test")).rejects.toMatchObject({ kind: "api", errors: [{ code: "invite_mail_failed" }] });
    expect(fetcher).toHaveBeenCalledTimes(4);
    const requests = vi.fn().mockImplementation(() => Promise.resolve(failure(422, "weak_password")));
    vi.stubGlobal("fetch", requests);
    await expect(api.inviteUser("Abc Xyz", "q1w@example.test")).rejects.toMatchObject({ kind: "api", errors: [{ code: "weak_password" }] });
    expect(requests).toHaveBeenCalledTimes(6);
  });
});

describe("toAppError", () => {
  it("preserves AppError and treats all non-AppError values as internal", async () => {
    const { AppError, toAppError } = await import("./api");
    const error = new AppError("offline");
    expect(toAppError(error)).toBe(error);
    expect(toAppError({ kind: "Offline" })).toMatchObject({ kind: "internal" });
    expect(toAppError({ kind: "Api", status: 429, errors: [{ field: null, code: "too_many_requests" }] })).toMatchObject({ kind: "internal" });
  });
});
