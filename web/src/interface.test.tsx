import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { focusManager } from "@tanstack/react-query";

import { App } from "./App";
import { apiError, clearFetch, envelope, machine, machineId, monitor, monitorId, page, signedIn, signedOut, type FetchInput, type Monitor, type Payload } from "./testing";

type Handler = (path: string, input: FetchInput) => unknown;
const hours = (last: string, rest = "up") => [...Array<string>(23).fill(rest), last];
const minutesAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const up = (overrides: Partial<Monitor> = {}) => monitor({ state: "up", down_since: null, last_checked_at: "2026-12-31T03:01:00Z", last_latency_ms: 85, ...overrides });

function overview(monitors: Monitor[], extra: Handler = (path) => { throw new Error(`Unexpected path: ${path}`); }, permissions: string[] = []) {
  signedIn((requestPath, input) => {
    const path = String(requestPath);
    if (path.startsWith("/api/machines?")) return page([machine()]);
    if (path.startsWith("/api/monitors?")) return page(monitors);
    if (path === `/api/machines/${machineId}`) return envelope(machine());
    return extra(path, input);
  }, permissions);
}

beforeEach(() => { localStorage.clear(); window.history.replaceState(null, "", "/"); window.scrollTo = (() => undefined) as typeof window.scrollTo; });
afterEach(() => {
  cleanup();
  clearFetch();
});

describe("languages", () => {
  it("starts in English and follows the language stored in the account", async () => {
    let language = "en";
    overview([monitor()], (path) => path === "/api/settings" ? envelope({ language }) : Promise.reject(apiError(404, "not_found")));
    const view = render(<App />);
    expect(await screen.findByRole("heading", { name: "API is down" })).toBeTruthy();
    expect(document.documentElement.lang).toBe("en");
    view.unmount();
    language = "id";
    render(<App />);
    expect(await screen.findByRole("heading", { name: "API sedang mati" })).toBeTruthy();
    expect(document.documentElement.lang).toBe("id");
    expect(localStorage.getItem("keelwatch.language")).toBe("id");
  });

  it("keeps what was typed and translates the error when the language changes on the login page", async () => {
    const user = userEvent.setup();
    signedOut((requestPath) => {
      if (requestPath === "/api/auth/web/login") throw apiError(401, "invalid_credentials");
      throw new Error(`Unexpected path: ${requestPath}`);
    });
    render(<App />);
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "WrongPass#9");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByText("Wrong email or password")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Indonesia" }));
    expect(screen.getByText("Email atau password salah")).toBeTruthy();
    expect(screen.getByLabelText("Email")).toHaveProperty("value", "rani@example.test");
    expect(screen.getByLabelText("Password")).toHaveProperty("value", "WrongPass#9");
    expect(localStorage.getItem("keelwatch.language")).toBe("id");
  });

  it("saves a language chosen on the login page to the account once", async () => {
    const user = userEvent.setup();
    const saved: unknown[] = [];
    signedOut((requestPath, { method, body }) => {
      if (requestPath === "/api/auth/web/login") return null;
      const path = String(requestPath);
      if (path === "/api/auth/me") return envelope({ id: "1", name: "Rani", email: "rani@example.test", role: "user", permissions: [] });
      if (path === "/api/settings") {
        if (method === "PUT") { saved.push(body); return envelope(body); }
        return envelope({ language: "en" });
      }
      return page([]);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Indonesia" }));
    await user.type(screen.getByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
    expect(saved).toEqual([{ language: "id" }]);
  });

  const signInServer = (account: { language: string }, put: (language: string) => unknown) => signedOut((requestPath, { method, body }) => {
    if (requestPath === "/api/auth/web/login") return null;
    const path = String(requestPath);
    if (path === "/api/auth/me") return envelope({ id: "1", name: "Rani", email: "rani@example.test", role: "user", permissions: [] });
    if (path === "/api/settings") return method === "PUT" ? put((body as { language: string }).language) : envelope(account);
    return path.startsWith("/api/auth/sessions") ? envelope([]) : page([]);
  });
  const signIn = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.type(await screen.findByLabelText("Email"), "rani@example.test");
    await user.type(screen.getByLabelText("Password"), "StrongPass#9");
    await user.click(screen.getByRole("button", { name: "Masuk" }));
  };

  it("keeps a language picked on the login page when the app restarts before sign-in", async () => {
    const user = userEvent.setup();
    const account = { language: "en" };
    signInServer(account, (language) => { account.language = language; return envelope({ language }); });
    const view = render(<App />);
    await user.click(await screen.findByRole("button", { name: "Indonesia" }));
    view.unmount();
    render(<App />);
    await signIn(user);
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
    await waitFor(() => expect(account.language).toBe("id"));
  });

  it("saves the language already shown on the login page when it is picked", async () => {
    const user = userEvent.setup();
    localStorage.setItem("keelwatch.language", "id");
    const account = { language: "en" };
    signInServer(account, (language) => { account.language = language; return envelope({ language }); });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Indonesia" }));
    await signIn(user);
    await waitFor(() => expect(account.language).toBe("id"));
    expect(await screen.findByRole("heading", { name: "Belum ada server" })).toBeTruthy();
  });

  it("does not let a slow save from the login page replace a later choice", async () => {
    const user = userEvent.setup();
    const account = { language: "en" };
    const release: (() => void)[] = [];
    signInServer(account, (language) => language === "id"
      ? new Promise((resolve) => release.push(() => { account.language = "id"; resolve(envelope({ language })); }))
      : (account.language = language, envelope({ language })));
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Indonesia" }));
    await signIn(user);
    await user.click(await screen.findByRole("link", { name: "Pengaturan" }));
    await user.click(await screen.findByRole("button", { name: "English" }));
    await act(async () => release[0]?.());
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeTruthy();
    expect(account.language).toBe("en");
  });

  it("changes the language in settings and keeps the old one when saving fails", async () => {
    const user = userEvent.setup();
    let fail = true;
    overview([], (path, args) => {
      if (path === "/api/settings" && args.method === "PUT") { if (fail) throw new TypeError("network"); return envelope(args.body); }
      if (path === "/api/settings") return envelope({ language: "en" });
      return envelope([]);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    await user.click(await screen.findByRole("button", { name: "Indonesia" }));
    expect(await screen.findByText("Can't reach the server")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Settings" })).toBeTruthy();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Indonesia" }));
    expect(await screen.findByRole("heading", { name: "Pengaturan" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Indonesia" }).getAttribute("aria-pressed")).toBe("true");
  });
});

describe("overview", () => {
  const tone = () => document.querySelector("[data-tone]")?.getAttribute("data-tone");

  it("says what is down, why and for how long", async () => {
    const down = monitor({ name: "Shop API", down_since: minutesAgo(23), down_error_kind: "status", down_status_code: 503, history: hours("down") });
    overview([down, up({ id: "web", name: "Web", history: hours("up") }), up({ id: "off", name: "Off", paused: true })]);
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Shop API is down" })).toBeTruthy();
    expect(tone()).toBe("down");
    expect(screen.getByText(/^For 23 minutes\. Answered with status 503\. Since /)).toBeTruthy();
    expect(screen.getByText("1 up, 1 paused.")).toBeTruthy();
    const card = (name: string) => within(screen.getByRole("link", { name }).closest("li")!);
    expect(card("Shop API").getByText("Answered with status 503")).toBeTruthy();
    expect(card("Shop API").getByText("example.com/health")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Shop API" }).closest("li")?.title).toBe("Last 24 hours: down during 1 hour, up during 23 hours");
    expect(card("Off").getByText("Not checked while paused")).toBeTruthy();
    expect(screen.getByRole("img", { name: "Last 24 hours: down during 1 hour, up during 23 hours" })).toBeTruthy();
    expect(screen.getByRole("img", { name: "Last 24 hours: up during 24 hours" })).toBeTruthy();
  });

  it("does not look healthy when the data can no longer be refreshed", async () => {
    let offline = false;
    signedIn((requestPath, { method, body }) => {
      if (offline) throw new TypeError("network");
      return String(requestPath).startsWith("/api/machines?") ? page([machine()]) : page([up()]);
    });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "All services are up" })).toBeTruthy();
    expect(tone()).toBe("up");
    offline = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(tone()).toBe("calm"));
    expect(screen.getByRole("heading", { level: 1, name: "Overview" })).toBeTruthy();
  });

  it.each(["/api/machines/", "/api/monitors?"])("turns a healthy server page neutral when %s can no longer be read", async (broken) => {
    let offline = false;
    signedIn((_requestPath, { method, body }) => {
      const path = String(_requestPath);
      if (offline && path.startsWith(broken)) throw new TypeError("network");
      if (path.startsWith("/api/machines?")) return page([machine()]);
      return path.startsWith("/api/monitors?") ? page([up(), up({ id: "off", name: "Off", paused: true })]) : envelope(machine());
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("link", { name: machine().name }));
    expect(await screen.findByRole("button", { name: "Edit server" })).toBeTruthy();
    await waitFor(() => expect(tone()).toBe("up"));
    offline = true;
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(tone()).toBe("calm"));
  });

  it.each([
    ["All services are up", [up()]],
    ["All active services are up", [up(), up({ id: "off", paused: true })]],
    ["No services are down", [up(), monitor({ id: "new", state: "pending", last_checked_at: null, down_since: null })]],
    ["All services are paused", [up({ paused: true })]],
    ["No services yet", []],
  ])("uses the title for the situation: %s", async (title, monitors) => {
    overview(monitors as Monitor[]);
    render(<App />);
    expect(await screen.findByRole("heading", { name: title, level: 1 })).toBeTruthy();
    expect(tone()).toBe(title === "All services are up" || title === "All active services are up" ? "up" : "calm");
  });

  it("works with a server that does not send the history yet", async () => {
    overview([up()]);
    render(<App />);
    expect(await screen.findByRole("link", { name: "API" })).toBeTruthy();
    expect(screen.queryByRole("img", { name: /Last 24 hours/ })).toBeNull();
  });
});

describe("service page", () => {
  const points = (values: (number | null)[], down: number[] = []) => values.map((latency_ms, index) => ({ started_at: new Date(Date.UTC(2027, 0, 1, 0, index * 15)).toISOString(), latency_ms, down: down.includes(index) }));
  const detail = (latency: () => unknown, record = up()) => overview([record], (path) => {
    if (path === `/api/monitors/${monitorId}`) return envelope({ ...record, uptime: { day: 98.4, week: null, month: 99.9 } });
    if (path === `/api/monitors/${monitorId}/latency`) return latency();
    if (path.startsWith(`/api/monitors/${monitorId}/`)) return page([], 1, false, 20);
    throw new Error(`Unexpected path: ${path}`);
  });

  it("summarizes the response times and reads out single points", async () => {
    detail(() => envelope({ observed_at: "2027-01-02T00:00:00Z", points: points([100, 200, null, 300], [2]) }));
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("link", { name: "API" }));
    const chart = await screen.findByRole("region", { name: "Response time, last 24 hours" });
    expect(within(chart).getByText("Average 200 ms. Each point covers 15 minutes. Shaded parts had failed checks.")).toBeTruthy();
    const slider = within(chart).getByRole("slider");
    fireEvent.change(slider, { target: { value: "3" } });
    expect(slider.getAttribute("aria-valuetext")).toMatch(/: 300 ms$/);
    fireEvent.change(slider, { target: { value: "2" } });
    expect(slider.getAttribute("aria-valuetext")).toMatch(/: down$/);
  });

  it("says that checks failed when a day has no response times", async () => {
    detail(() => envelope({ observed_at: "2027-01-02T00:00:00Z", points: points([null, null], [1]) }));
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("link", { name: "API" }));
    expect(await screen.findByText("No response times in the last 24 hours. Shaded parts had failed checks.")).toBeTruthy();
  });

  it("keeps the status code of every check and the end of an incident", async () => {
    const user = userEvent.setup();
    overview([up()], (path) => {
      if (path === `/api/monitors/${monitorId}`) return envelope({ ...up(), uptime: { day: 98.4, week: null, month: 99.9 } });
      if (path.endsWith("/latency")) throw apiError(404, "not_found");
      if (path.includes("/incidents")) return page([{ id: "i", started_at: "2026-12-30T03:00:00Z", ended_at: "2026-12-30T04:10:00Z", error_kind: "timeout", status_code: 502 }], 1, false, 20);
      return page([{ checked_at: "2026-12-31T03:00:00Z", outcome: "up", status_code: 204, latency_ms: 60, error_kind: null }], 1, false, 20);
    });
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "API" }));
    const incidents = await screen.findByRole("region", { name: "Incidents" });
    expect(await within(incidents).findByText("No answer in time. Answered with status 502")).toBeTruthy();
    expect([...incidents.querySelectorAll("time")].map((time) => time.dateTime)).toEqual(["2026-12-30T03:00:00Z", "2026-12-30T04:10:00Z"]);
    await user.click(screen.getByRole("button", { name: "See all check results" }));
    expect(await screen.findByText("Answered with status 204")).toBeTruthy();
  });

  it("stays open without a chart when the server has no response-time route", async () => {
    let asked = false;
    detail(() => { asked = true; throw apiError(404, "not_found"); });
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("link", { name: "API" }));
    await waitFor(() => expect(asked).toBe(true));
    expect(await screen.findByRole("heading", { name: "API" })).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("region", { name: "Response time, last 24 hours" })).toBeNull());
    expect(screen.queryByText("The service is no longer available.")).toBeNull();
  });

  it("explains an outage at the top", async () => {
    detail(() => { throw apiError(404, "not_found"); }, monitor({ down_since: minutesAgo(61), down_error_kind: "timeout" }));
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("link", { name: "API" }));
    expect(await screen.findByText("Down for 1 hour 1 minute")).toBeTruthy();
    expect(document.querySelector("[data-tone]")?.getAttribute("data-tone")).toBe("down");
    expect(screen.getByText(/No answer in time\. Since/)).toBeTruthy();
  });
});

describe("settings", () => {
  it("shows the users tab only to people who may use it", async () => {
    const user = userEvent.setup();
    const extra: Handler = (path) => path.startsWith("/api/users?") ? page([]) : envelope([]);
    overview([], extra);
    const view = render(<App />);
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    expect(screen.queryByRole("button", { name: "Users" })).toBeNull();
    view.unmount();
    overview([], extra, ["users:list"]);
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    await user.click(screen.getByRole("link", { name: "Users" }));
    expect(screen.getByRole("link", { name: "Users" }).getAttribute("aria-current")).toBe("page");
    expect(await screen.findByText("No users yet.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Invite user" })).toBeNull();
  });

  it("hides the user list and the invite dialog as soon as the permission is gone", async () => {
    const user = userEvent.setup();
    const permissions = ["users:list", "users:create"];
    overview([], (path) => path.startsWith("/api/users?") ? page([{ id: "2", name: "Siti", email: "siti@example.test", role: { display_name: "User" }, created_at: "2026-12-31T03:00:00Z" }]) : envelope([]), permissions);
    render(<App />);
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    await user.click(screen.getByRole("link", { name: "Users" }));
    expect(await screen.findByText("siti@example.test")).toBeTruthy();
    const refocus = () => act(async () => { focusManager.setFocused(false); focusManager.setFocused(true); });
    permissions.splice(0, 2, "users:create");
    await refocus();
    await waitFor(() => expect(screen.queryByText("siti@example.test")).toBeNull());
    await user.click(screen.getByRole("button", { name: "Invite user" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    permissions.splice(0, 1, "users:list");
    await refocus();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    focusManager.setFocused(undefined);
  });
});
