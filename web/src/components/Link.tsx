import type { AnchorHTMLAttributes, MouseEvent, ReactNode } from "react";

import { pathOf, usePage, type Page } from "../lib/route";

export function Link({ to, className, children, onClick, ...props }: Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href"> & { to: Page; children: ReactNode }) {
  const [, navigate] = usePage();
  const href = pathOf(to);
  const click = (event: MouseEvent<HTMLAnchorElement>) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    onClick?.(event);
    if (event.defaultPrevented) return;
    event.preventDefault();
    navigate(to);
  };
  return <a {...props} href={href} className={className} onClick={click}>{children}</a>;
}
