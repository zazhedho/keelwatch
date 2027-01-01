import { invoke } from "@tauri-apps/api/core";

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

const fieldCopy: Record<string, Record<string, string>> = {
  name: {
    required: "Isi nama.",
    too_long: "Nama terlalu panjang.",
    invalid_format: "Nama berisi karakter yang tidak diizinkan.",
  },
  note: {
    too_long: "Catatan maksimal 500 karakter.",
    invalid_format: "Catatan berisi karakter yang tidak diizinkan.",
  },
  email: {
    required: "Isi email.",
    too_long: "Email terlalu panjang.",
    invalid_format: "Masukkan alamat email yang valid.",
    conflict: "Email sudah digunakan.",
  },
  url: {
    required: "Isi alamat layanan.",
    too_long: "Alamat maksimal 2.048 karakter.",
    invalid_format: "Masukkan alamat HTTP atau HTTPS publik.",
  },
  expected_status: { out_of_range: "Status harus berupa bilangan bulat antara 100 dan 599." },
  current_password: { required: "Isi password saat ini.", invalid_format: "Password saat ini salah." },
  new_password: { required: "Isi password baru.", weak_password: "Pilih password yang lebih kuat." },
};

const codeCopy: Record<string, string> = {
  invalid_credentials: "Email atau password salah",
  unauthorized: "Sesi berakhir. Masuk lagi.",
  forbidden: "Anda tidak punya akses.",
  not_found: "Data tidak ditemukan.",
  bad_request: "Permintaan tidak dapat diproses.",
  method_not_allowed: "Permintaan tidak dapat diproses.",
  conflict: "Data sudah digunakan.",
  limit_reached: "Batas jumlah sudah tercapai.",
  invite_mail_failed: "Akun sudah ada. Email undangan belum diminta.",
  too_many_requests: "Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi.",
  payload_too_large: "Data terlalu besar.",
  unsupported_media_type: "Permintaan tidak dapat diproses.",
  service_unavailable: "Server tidak bisa dihubungi",
  internal_server_error: "Permintaan gagal. Coba lagi.",
};

export function fieldError(error: unknown, field: string): string | undefined {
  if (!(error instanceof AppError)) return undefined;
  const item = error.errors.find((entry) => entry.field === field);
  return item ? fieldCopy[field]?.[item.code] ?? "Periksa bagian ini." : undefined;
}

export function formError(error: unknown): string | undefined {
  if (!(error instanceof AppError)) return undefined;
  if (error.kind === "offline") return "Server tidak bisa dihubungi";
  if (error.kind === "signed_out") return undefined;
  if (error.kind === "internal") return "Permintaan gagal. Coba lagi.";
  const item = error.errors.find((entry) => entry.field === null) ?? error.errors[0];
  if (!item) return error.status === 429 ? codeCopy.too_many_requests : "Permintaan gagal. Coba lagi.";
  if (item.field !== null && fieldCopy[item.field]?.[item.code]) return undefined;
  return codeCopy[item.code] ?? fieldCopy[item.field ?? ""]?.[item.code] ?? "Periksa isian dan coba lagi.";
}
