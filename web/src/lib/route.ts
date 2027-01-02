import { useSyncExternalStore } from "react";

export type Page =
  | { name: "overview" }
  | { name: "machine"; id: string }
  | { name: "monitor"; id: string }
  | { name: "settings"; tab: "account" | "users" };

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function parsePath(path: string): Page | null {
  const clean = path.replace(/\/+$/, "") || "/";
  if (clean === "/") return { name: "overview" };
  if (clean === "/settings") return { name: "settings", tab: "account" };
  if (clean === "/settings/users") return { name: "settings", tab: "users" };
  const match = /^\/(servers|services)\/([^/]+)$/.exec(clean);
  if (!match || !uuid.test(match[2]!)) return null;
  return match[1] === "servers" ? { name: "machine", id: match[2]! } : { name: "monitor", id: match[2]! };
}

export function pathOf(page: Page): string {
  if (page.name === "machine") return `/servers/${page.id}`;
  if (page.name === "monitor") return `/services/${page.id}`;
  if (page.name === "settings") return page.tab === "users" ? "/settings/users" : "/settings";
  return "/";
}

export function isCurrent(page: Page): boolean {
  return pathOf(parsePath(window.location.pathname) ?? { name: "overview" }) === pathOf(page);
}

const listeners = new Set<() => void>();
let currentPage: Page | undefined;
let listening = false;

function snapshot(): Page {
  currentPage ??= parsePath(window.location.pathname) ?? { name: "overview" };
  return currentPage;
}

function updateFromAddress() {
  const path = window.location.pathname;
  const parsed = parsePath(path);
  const next = parsed ?? { name: "overview" };
  if (!parsed && path !== "/") window.history.replaceState(null, "", "/");
  if (pathOf(snapshot()) === pathOf(next)) return;
  currentPage = next;
  listeners.forEach((listener) => listener());
}

export function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!listening) {
    window.addEventListener("popstate", updateFromAddress);
    window.addEventListener("keelwatch:navigate", updateFromAddress);
    listening = true;
  }
  updateFromAddress();
  return () => {
    listeners.delete(listener);
    if (!listeners.size && listening) {
      window.removeEventListener("popstate", updateFromAddress);
      window.removeEventListener("keelwatch:navigate", updateFromAddress);
      listening = false;
    }
  };
}

export function navigate(next: Page, options?: { replace?: boolean }) {
  const path = pathOf(next);
  const currentPath = parsePath(window.location.pathname);
  if (currentPath && pathOf(currentPath) === path) {
    window.dispatchEvent(new Event("keelwatch:navigate"));
    return;
  }
  window.history[options?.replace ? "replaceState" : "pushState"](null, "", path);
  currentPage = next;
  listeners.forEach((listener) => listener());
  window.dispatchEvent(new Event("keelwatch:navigate"));
  window.scrollTo(0, 0);
}

export function usePage(): Page {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
