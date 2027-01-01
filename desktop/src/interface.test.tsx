import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { clearMocks } from "@tauri-apps/api/mocks";

import { App } from "./App";
import { apiError, envelope, machine, machineId, monitor, monitorId, page, signedIn, signedOut, type Monitor, type Payload } from "./testing";

type Handler = (path: string, args: Payload) => unknown;
const hours = (last: string, rest = "up") => [...Array<string>(23).fill(rest), last];
const minutesAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const up = (overrides: Partial<Monitor> = {}) => monitor({ state: "up", down_since: null, last_checked_at: "2026-12-31T03:01:00Z", last_latency_ms: 85, ...overrides });

function overview(monitors: Monitor[], extra: Handler = (path) => { throw new Error(`Unexpected path: ${path}`); }, permissions: string[] = []) {
  signedIn((command, args) => {
    if (command !== "api_request") throw new Error(`Unexpected command: ${command}`);
    const path = String(args.path);
    if (path.startsWith("/api/machines?")) return page([machine()]);
    if (path.startsWith("/api/monitors?")) return page(monitors);
    if (path === `/api/machines/${machineId}`) return envelope(machine());
    return extra(path, args);
  }, permissions);
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  clearMocks();
});

describe("languages", () => {
  it("starts in English and follows the language stored in the account", async () => {
    let language = "en";
    overview([monitor()], (path) => path === "/api/settings" ? envelope({ language }) : Promise.reject(apiError(404, "not_found")));
    const view = render(<App />);
    expect(await screen.findByRole("heading", { name: "Your only service is down" })).toBeTruthy();
    expect(document.documentElement.lang).toBe("en");
    view.unmount();
    language = "id";
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Satu-satunya layanan mati" })).toBeTruthy();
    expect(document.documentElement.lang).toBe("id");
    expect(localStorage.getItem("keelwatch.language")).toBe("id");
  });

  it("keeps what was typed and translates the error when the language changes on the login page", async () => {
    const user = userEvent.setup();
    signedOut((command) => {
      if (command === "login") throw apiError(401, "invalid_credentials");
      throw new Error(`Unexpected command: ${command}`);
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
    signedOut((command, args) => {
      if (command === "login") return null;
      const path = String(args.path);
      if (path === "/api/auth/me") return envelope({ id: "1", name: "Rani", email: "rani@example.test", role: "user", permissions: [] });
      if (path === "/api/settings") {
        if (args.method === "PUT") { saved.push(args.body); return envelope(args.body); }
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

  it("changes the language in settings and keeps the old one when saving fails", async () => {
    const user = userEvent.setup();
    let fail = true;
    overview([], (path, args) => {
      if (path === "/api/settings" && args.method === "PUT") { if (fail) throw { kind: "Offline" }; return envelope(args.body); }
      if (path === "/api/settings") return envelope({ language: "en" });
      return envelope([]);
    });
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Settings" }));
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
  it("says what is down, why and for how long", async () => {
    const down = monitor({ name: "Shop API", down_since: minutesAgo(23), down_error_kind: "status", down_status_code: 503, history: hours("down") });
    overview([down, up({ id: "web", name: "Web", history: hours("up") })]);
    render(<App />);
    expect(await screen.findByRole("heading", { name: "1 of 2 services is down" })).toBeTruthy();
    const outages = screen.getByRole("region", { name: "Outages" });
    expect(within(outages).getByText("Shop API has been down for 23 minutes")).toBeTruthy();
    expect(outages.textContent).toContain("Answered with status 503. Since ");
    expect(screen.getByRole("img", { name: "Last 24 hours: down during 1 hour, up during 23 hours" })).toBeTruthy();
    expect(screen.getByRole("img", { name: "Last 24 hours: up during 24 hours" })).toBeTruthy();
    expect(screen.getAllByText("example.com/health")).toHaveLength(2);
  });

  it("names the three longest outages and counts the rest", async () => {
    overview([5, 50, 20, 40, 30].map((age) => monitor({ id: `m${age}`, name: `S${age}`, down_since: minutesAgo(age) })));
    render(<App />);
    const outages = await screen.findByRole("region", { name: "Outages" });
    expect(within(outages).getAllByRole("listitem").map((item) => item.textContent?.match(/S\d+/)?.[0])).toEqual(["S50", "S40", "S30"]);
    expect(within(outages).getByText("2 more services down, listed below")).toBeTruthy();
  });

  it.each([
    ["All services are up", [up()]],
    ["No services are down", [up(), monitor({ id: "new", state: "pending", last_checked_at: null, down_since: null })]],
    ["All services are paused", [up({ paused: true })]],
    ["No services yet", []],
  ])("uses the title for the situation: %s", async (title, monitors) => {
    overview(monitors as Monitor[]);
    render(<App />);
    expect(await screen.findByRole("heading", { name: title, level: 1 })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Outages" })).toBeNull();
  });

  it("works with a server that does not send the history yet", async () => {
    overview([up()]);
    render(<App />);
    expect(await screen.findByRole("button", { name: "API" })).toBeTruthy();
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
    await userEvent.setup().click(await screen.findByRole("button", { name: "API" }));
    const chart = await screen.findByRole("region", { name: "Response time, last 24 hours" });
    expect(within(chart).getByText("Average 200 ms, highest 300 ms. Shaded parts had failed checks.")).toBeTruthy();
    const slider = within(chart).getByRole("slider");
    fireEvent.change(slider, { target: { value: "3" } });
    expect(slider.getAttribute("aria-valuetext")).toMatch(/: 300 ms$/);
    fireEvent.change(slider, { target: { value: "2" } });
    expect(slider.getAttribute("aria-valuetext")).toMatch(/: down$/);
  });

  it("stays open without a chart when the server has no response-time route", async () => {
    let asked = false;
    detail(() => { asked = true; throw apiError(404, "not_found"); });
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("button", { name: "API" }));
    await waitFor(() => expect(asked).toBe(true));
    expect(await screen.findByRole("heading", { name: "API" })).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("region", { name: "Response time, last 24 hours" })).toBeNull());
    expect(screen.queryByText("The service is no longer available.")).toBeNull();
  });

  it("explains an outage at the top", async () => {
    detail(() => { throw apiError(404, "not_found"); }, monitor({ down_since: minutesAgo(61), down_error_kind: "timeout" }));
    render(<App />);
    await userEvent.setup().click(await screen.findByRole("button", { name: "API" }));
    expect(await screen.findByText("Down for 1 hour 1 minute")).toBeTruthy();
    expect(screen.getByText(/No answer in time\. Since/)).toBeTruthy();
  });
});

describe("settings", () => {
  it("shows the users tab only to people who may use it", async () => {
    const user = userEvent.setup();
    const extra: Handler = (path) => path.startsWith("/api/users?") ? page([]) : envelope([]);
    overview([], extra);
    const view = render(<App />);
    await user.click(await screen.findByRole("button", { name: "Settings" }));
    expect(screen.queryByRole("button", { name: "Users" })).toBeNull();
    view.unmount();
    overview([], extra, ["users:list"]);
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Settings" }));
    await user.click(screen.getByRole("button", { name: "Users" }));
    expect(screen.getByRole("button", { name: "Users" }).getAttribute("aria-current")).toBe("page");
    expect(await screen.findByText("No users yet.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Invite user" })).toBeNull();
  });
});
