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
    expect(options.queries?.refetchInterval).toBe(30_000);
    expect(options.queries?.refetchIntervalInBackground).toBe(false);
    expect(options.mutations?.retry).toBe(false);
  });

  it("reads every page and stops when pagination ends", async () => {
    const calls: string[] = [];
    mockIPC((command, payload) => {
      const args = (payload ?? {}) as Record<string, unknown>;
      calls.push(String(args.path));
      return {
        current_page: args.path === "/api/users?page=1&limit=100" ? 1 : 2,
        next_page: args.path === "/api/users?page=1&limit=100",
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
      return { current_page: calls, next_page: true, data: [] };
    });
    await expect(getAll<string>(new SessionGate(), "/api/users")).rejects.toMatchObject({ kind: "internal" });
    expect(calls).toBe(100);
  });
});
