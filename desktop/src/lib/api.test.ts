import { describe, expect, it } from "vitest";

import { toAppError } from "./api";

describe("Tauri AppError serialization", () => {
  it("maps the Rust enum tags into the typed UI errors", () => {
    expect(toAppError({ kind: "Offline" }).kind).toBe("offline");
    expect(toAppError({ kind: "SignedOut" }).kind).toBe("signed_out");
    expect(toAppError({ kind: "Internal" }).kind).toBe("internal");
    expect(toAppError({ kind: "Api", status: 429, errors: [{ field: null, code: "too_many_requests", message: "hidden" }] }))
      .toMatchObject({ kind: "api", status: 429, errors: [{ field: null, code: "too_many_requests" }] });
  });
});
