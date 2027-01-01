import { afterEach, describe, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";

import { AppError } from "./api";
import { createQueryClient, getAll, SessionGate } from "./queries";

afterEach(clearMocks);

describe("SessionGate", () => {
  it("drops an earlier user's late reply without signing out the new session", async () => {
    const gate = new SessionGate();
    let signedOutCount = 0;
    gate.setSignedOutHandler(() => { signedOutCount += 1; });
    let finish: ((value: string) => void) | undefined;
    const oldRequest = gate.run(() => new Promise<string>((resolve) => { finish = resolve; }));
    gate.expire();
    gate.authenticate();
    finish?.("old account data");
    await expect(oldRequest).rejects.toBeInstanceOf(AppError);
    expect(signedOutCount).toBe(1);
  });
});

describe("query defaults", () => {
  it("does not retry failures and only refreshes in a visible window", () => {
    const options = createQueryClient(new SessionGate()).getDefaultOptions();
    expect(options.queries?.retry).toBe(false);
    expect(options.queries?.networkMode).toBe("always");
    expect(options.queries?.refetchInterval).toBe(30_000);
    expect(options.queries?.refetchIntervalInBackground).toBe(false);
    expect(options.mutations?.retry).toBe(false);
    expect(options.mutations?.networkMode).toBe("always");
  });

  it("reads every page and stops when pagination ends", async () => {
    const calls: string[] = [];
    mockIPC((command, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      calls.push(String(args.path));
      return {
        log_id: "00000000-0000-4000-8000-000000000000",
        code: 200,
        status: true,
        message: "success",
        total_data: 101,
        total_pages: 2,
        current_page: args.path === "/api/users?page=1&limit=100" ? 1 : 2,
        next_page: args.path === "/api/users?page=1&limit=100",
        prev_page: args.path === "/api/users?page=2&limit=100",
        limit: 100,
        data: [args.path === "/api/users?page=1&limit=100" ? "first" : "second"],
      };
    });
    await expect(getAll<string>(new SessionGate(), "/api/users")).resolves.toEqual(["first", "second"]);
    expect(calls).toEqual(["/api/users?page=1&limit=100", "/api/users?page=2&limit=100"]);
  });

  it("stops after one hundred pages if the server never ends pagination", async () => {
    let calls = 0;
    mockIPC(() => {
      calls += 1;
      return {
        log_id: "00000000-0000-4000-8000-000000000000",
        code: 200,
        status: true,
        message: "success",
        total_data: 10_001,
        total_pages: 101,
        current_page: calls,
        next_page: true,
        prev_page: calls > 1,
        limit: 100,
        data: [],
      };
    });
    await expect(getAll<string>(new SessionGate(), "/api/users")).rejects.toMatchObject({ kind: "internal" });
    expect(calls).toBe(100);
  });
});
