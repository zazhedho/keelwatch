import { invoke } from "@tauri-apps/api/core";

import type { Text } from "./i18n/en";
import type { Envelope } from "./types";

export type ApiFieldError = { field: string | null; code: string };
export type ErrorKind = "offline" | "signed_out" | "api" | "internal";

export class AppError extends Error {
  constructor(
    readonly kind: ErrorKind,
    readonly status?: number,
    readonly errors: ApiFieldError[] = [],
  ) {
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

async function command<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch (error) {
    throw toAppError(error);
  }
}

export const api = {
  sessionState: () => command<"signed_in" | "signed_out">("session_state"),
  login: (email: string, password: string) => command<void>("login", { email, password }),
  logout: () => command<void>("logout"),
  changePassword: (currentPassword: string, newPassword: string) =>
    command<void>("change_password", { currentPassword, newPassword }),
  forgotPassword: (email: string) => command<void>("forgot_password", { email }),
  inviteUser: (name: string, email: string) => command<void>("invite_user", { name, email }),
  request: <T>(method: "GET" | "POST" | "PUT" | "DELETE", path: string, body?: unknown) =>
    command<Envelope<T>>("api_request", { method, path, ...(body === undefined ? {} : { body }) }),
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
