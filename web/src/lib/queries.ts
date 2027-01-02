import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query";

import { AppError, api, toAppError } from "./api";
import type { Language } from "./i18n";
import type { Envelope, Settings } from "./types";

export class SessionGate {
  private generation = 0;
  private active = true;
  private onSignedOut: () => void = () => undefined;

  setSignedOutHandler(handler: () => void) {
    this.onSignedOut = handler;
  }

  expire() {
    if (!this.active) return;
    this.active = false;
    this.generation += 1;
    this.onSignedOut();
  }

  authenticate() {
    this.active = true;
    this.generation += 1;
  }

  async run<T>(operation: () => Promise<T>): Promise<T> {
    const generation = this.generation;
    for (let attempt = 0; attempt < 2; attempt += 1) {
      try {
        const value = await operation();
        if (generation !== this.generation) throw new AppError("internal");
        return value;
      } catch (error) {
        if (generation !== this.generation) throw new AppError("internal");
        const appError = toAppError(error);
        if (appError.kind === "signed_out" && attempt === 0) continue;
        if (appError.kind === "signed_out") this.expire();
        throw appError;
      }
    }
    throw new AppError("internal");
  }
}

export function createQueryClient(gate: SessionGate) {
  const checkSignedOut = (error: unknown) => {
    if (error instanceof AppError && error.kind === "signed_out") gate.expire();
  };
  return new QueryClient({
    queryCache: new QueryCache({ onError: checkSignedOut }),
    mutationCache: new MutationCache({ onError: checkSignedOut }),
    defaultOptions: {
      queries: {
        retry: false,
        networkMode: "always",
        refetchInterval: 30_000,
        refetchIntervalInBackground: false,
      },
      mutations: { retry: false, networkMode: "always" },
    },
  });
}

function data<T>(result: Envelope<T>): T {
  if (result.data === undefined) throw new AppError("internal");
  return result.data;
}

export async function getData<T>(gate: SessionGate, path: string): Promise<T> {
  return gate.run(async () => data(await api.request<T>("GET", path)));
}

// The scope makes saves run one after another, so an older choice never replaces a newer one.
export const languageSave = (gate: SessionGate) => ({
  scope: { id: "language" },
  mutationFn: (language: Language) => gate.run(async () => data(await api.request<Settings>("PUT", "/api/settings", { language }))),
});

export async function getAll<T>(gate: SessionGate, path: string): Promise<T[]> {
  const items: T[] = [];
  const separator = path.includes("?") ? "&" : "?";
  for (let page = 1; page <= 100; page += 1) {
    const result = await gate.run(() => api.request<T[]>("GET", `${path}${separator}page=${page}&limit=100`));
    if (!Array.isArray(result.data) || result.current_page !== page) throw new AppError("internal");
    items.push(...result.data);
    if (!result.next_page) return items;
  }
  throw new AppError("internal");
}

export async function getPage<T>(gate: SessionGate, path: string, page: number): Promise<Envelope<T[]>> {
  const result = await gate.run(() => api.request<T[]>("GET", `${path}?page=${page}&limit=20`));
  if (!Array.isArray(result.data) || result.current_page !== page) throw new AppError("internal");
  return result;
}
