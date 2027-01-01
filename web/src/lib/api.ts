import type { Text } from "./i18n/en";
import type { Envelope } from "./types";
import { generatePassword } from "./password";

export type ApiFieldError = { field: string | null; code: string };
export type ErrorKind = "offline" | "signed_out" | "api" | "internal";

export class AppError extends Error {
  constructor(readonly kind: ErrorKind, readonly status?: number, readonly errors: ApiFieldError[] = []) {
    super(kind);
    this.name = "AppError";
  }
}

export function isNotFound(error: unknown): boolean {
  return error instanceof AppError && error.kind === "api" && error.status === 404;
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null ? value as Record<string, unknown> : null;
}

function errorDetails(value: unknown): ApiFieldError[] {
  const recordValue = record(value);
  const details = recordValue?.error;
  return Array.isArray(details) ? details.flatMap((item) => {
    const detail = record(item);
    return detail && typeof detail.code === "string"
      ? [{ field: typeof detail.field === "string" ? detail.field : null, code: detail.code }]
      : [];
  }) : [];
}

export function toAppError(value: unknown): AppError {
  if (value instanceof AppError) return value;
  const error = record(value);
  if (!error) return new AppError("internal");
  const kind = error.kind;
  if (kind === "Offline") return new AppError("offline");
  if (kind === "SignedOut") return new AppError("signed_out");
  if (kind === "Internal") return new AppError("internal");
  if (kind === "Api" && typeof error.status === "number") {
    const errors = Array.isArray(error.errors) ? error.errors.flatMap((item) => {
      const detail = record(item);
      return detail && typeof detail.code === "string"
        ? [{ field: typeof detail.field === "string" ? detail.field : null, code: detail.code }]
        : [];
    }) : [];
    return new AppError("api", error.status, errors);
  }
  return new AppError("internal");
}

async function request<T>(method: string, path: string, body?: unknown, unauthorizedIsSignedOut = true): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      ...(body === undefined ? {} : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
      credentials: "same-origin",
      redirect: "error",
      cache: "no-store",
      signal: AbortSignal.timeout(30_000),
    });
  } catch {
    throw new AppError("offline");
  }
  let value: unknown;
  try {
    value = await response.json();
  } catch {
    throw new AppError("offline");
  }
  if (response.status === 401) throw new AppError(unauthorizedIsSignedOut ? "signed_out" : "api", 401, errorDetails(value));
  if (!response.ok) {
    if (response.status === 503) throw new AppError("offline", 503);
    throw new AppError("api", response.status, errorDetails(value));
  }
  const envelope = record(value);
  if (envelope?.status !== true || typeof envelope.code !== "number" || typeof envelope.message !== "string") {
    throw new AppError("offline");
  }
  return value as T;
}

export const api = {
  sessionState: async (): Promise<"signed_in" | "signed_out"> => {
    try {
      await request("GET", "/api/auth/me");
      return "signed_in";
    } catch (error) {
      if (error instanceof AppError && error.kind === "signed_out") return "signed_out";
      if (error instanceof AppError && error.kind === "offline") return "signed_in";
      throw error;
    }
  },
  login: async (email: string, password: string) => {
    await request("POST", "/api/auth/web/login", { email, password }, false);
  },
  logout: async () => {
    try {
      await request("POST", "/api/auth/logout");
    } catch (error) {
      if (error instanceof AppError && error.kind === "signed_out") return;
      throw error;
    }
  },
  changePassword: async (currentPassword: string, newPassword: string) => {
    await request("PUT", "/api/auth/password", { current_password: currentPassword, new_password: newPassword });
  },
  forgotPassword: async (email: string) => {
    await request("POST", "/api/auth/password/forgot", { email });
  },
  inviteUser: async (name: string, email: string) => {
    let last: unknown;
    for (let attempt = 0; attempt < 6; attempt += 1) {
      try {
        await request("POST", "/api/users", { name, email, password: generatePassword(name, email), role_id: "00000000-0000-0000-0000-000000000003" });
        try {
          await api.forgotPassword(email);
          return;
        } catch {
          throw new AppError("api", 502, [{ field: null, code: "invite_mail_failed" }]);
        }
      } catch (error) {
        last = error;
        if (!(error instanceof AppError) || error.kind !== "api" || !error.errors.some((item) => item.code === "weak_password")) throw error;
      }
    }
    throw last;
  },
  request: <T,>(method: "GET" | "POST" | "PUT" | "DELETE", path: string, body?: unknown) => request<Envelope<T>>(method, path, body),
};

export function fieldError(t: Text, error: unknown, field: string): string | undefined {
  if (!(error instanceof AppError)) return undefined;
  const item = error.errors.find((entry) => entry.field === field);
  return item ? t.fields[field]?.[item.code] ?? t.checkField : undefined;
}

export function formError(t: Text, error: unknown): string | undefined {
  if (!(error instanceof AppError)) return undefined;
  if (error.kind === "offline") return t.common.offline;
  if (error.kind === "signed_out") return undefined;
  if (error.kind === "internal") return t.common.requestFailed;
  const item = error.errors.find((entry) => entry.field === null) ?? error.errors[0];
  if (!item) return error.status === 429 ? t.codes.too_many_requests : t.common.requestFailed;
  if (item.field !== null && t.fields[item.field]?.[item.code]) return undefined;
  return t.codes[item.code] ?? t.checkForm;
}
