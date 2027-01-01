import { useCallback, useEffect, useState } from "react";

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

export function usePage(): [Page, (page: Page, options?: { replace?: boolean }) => void] {
  const [page, setPage] = useState<Page>(() => parsePath(window.location.pathname) ?? { name: "overview" });
  useEffect(() => {
    if (!parsePath(window.location.pathname)) window.history.replaceState(null, "", "/");
    const pop = () => setPage(parsePath(window.location.pathname) ?? { name: "overview" });
    window.addEventListener("popstate", pop);
    window.addEventListener("keelwatch:navigate", pop);
    return () => {
      window.removeEventListener("popstate", pop);
      window.removeEventListener("keelwatch:navigate", pop);
    };
  }, []);
  const navigate = useCallback((next: Page, options?: { replace?: boolean }) => {
    const path = pathOf(next);
    const currentPath = parsePath(window.location.pathname);
    if (currentPath && pathOf(currentPath) === path) return;
    window.history[options?.replace ? "replaceState" : "pushState"](null, "", path);
    setPage(next);
    window.dispatchEvent(new Event("keelwatch:navigate"));
    if (!options?.replace) window.scrollTo(0, 0);
  }, []);
  return [page, navigate];
}
