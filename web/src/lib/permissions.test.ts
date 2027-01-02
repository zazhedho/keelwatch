import { describe, expect, it } from "vitest";

import { can } from "./permissions";

describe("permission checks", () => {
  it("grants superadmins access when auth/me returns no explicit permissions", () => {
    expect(can({ role: "superadmin", permissions: [] }, "users:list")).toBe(true);
    expect(can({ role: "user", permissions: [] }, "users:list")).toBe(false);
    expect(can({ role: "user", permissions: ["users:create"] }, "users:create")).toBe(true);
  });
});
