import { afterEach, describe, expect, it } from "vitest";

import { AppError } from "./api";
import { createQueryClient, getAll, SessionGate } from "./queries";
import { clearFetch, installFetch } from "../testing";

afterEach(clearFetch);

describe("SessionGate", () => {
  it("repeats one signed-out operation and expires only after a second 401", async () => {
    const gate = new SessionGate();
    let expired = 0;
    gate.setSignedOutHandler(() => { expired += 1; });
    let calls = 0;
    await expect(gate.run(async () => {
      calls += 1;
      if (calls === 1) throw new AppError("signed_out", 401);
      return "completed";
    })).resolves.toBe("completed");
    expect(expired).toBe(0);
    calls = 0;
    await expect(gate.run(async () => {
      calls += 1;
      throw new AppError("signed_out", 401);
    })).rejects.toMatchObject({ kind: "signed_out" });
    expect(calls).toBe(2);
    expect(expired).toBe(1);
  });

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
    installFetch((path) => {
      calls.push(path);
      return {
        log_id: "00000000-0000-4000-8000-000000000000",
        code: 200,
        status: true,
        message: "success",
        total_data: 101,
        total_pages: 2,
        current_page: path === "/api/users?page=1&limit=100" ? 1 : 2,
        next_page: path === "/api/users?page=1&limit=100",
        prev_page: path === "/api/users?page=2&limit=100",
        limit: 100,
        data: [path === "/api/users?page=1&limit=100" ? "first" : "second"],
      };
    });
    await expect(getAll<string>(new SessionGate(), "/api/users")).resolves.toEqual(["first", "second"]);
    expect(calls).toEqual(["/api/users?page=1&limit=100", "/api/users?page=2&limit=100"]);
  });

  it("stops after one hundred pages if the server never ends pagination", async () => {
    let calls = 0;
    installFetch(() => {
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
