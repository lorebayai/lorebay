import "server-only";

import { headers } from "next/headers.js";

import type { Bases } from "../host";
import { safeNext } from "./safe-next";

export const addressHeader = "x-lorebay-address";
export const namespaceHeader = "x-lorebay-namespace";
/** Set by the proxy on the request whose sign-in the account store would no longer renew. */
export const signInEndedHeader = "x-lorebay-sign-in-ended";
export const inboxDocumentHeader = "x-lorebay-inbox-document";
export const languageHeader = "x-lorebay-language";
/** Set by the proxy on Next router reads so older browsers without Fetch Metadata still match. */
export const pageReadHeader = "x-lorebay-page-read";

export type InboxDocumentRestriction =
  "denied" | "scope-denied" | "unavailable";

export async function readInboxDocumentRestriction(): Promise<
  InboxDocumentRestriction | undefined
> {
  const restriction = (await headers()).get(inboxDocumentHeader);
  if (
    restriction === "denied" ||
    restriction === "scope-denied" ||
    restriction === "unavailable"
  )
    return restriction;
}

/** Whether the router asks, not the browser loading a page, also without Fetch Metadata. */
export function isPageRead(incoming: Headers): boolean {
  return (
    incoming.get(pageReadHeader) === "1" ||
    incoming.get("sec-fetch-dest") === "empty" ||
    incoming.has("rsc") ||
    incoming.get("accept") === "text/x-component"
  );
}

/** Returns the path and query set by the proxy for the current page. */
export async function requestAddress(): Promise<string> {
  return (await headers()).get(addressHeader) ?? "/";
}

/** Builds an address under the host's configured web base. */
export function webAddress(bases: Bases, path: string): URL {
  return new URL(bases.web.replace(/\/+$/, "") + path);
}

/** Where a return path leads: `next` where it is a safe one under the web base, else the start page. */
export function returnAddress(bases: Bases, next: unknown): URL {
  const base = new URL(bases.web);
  const prefix = base.pathname.replace(/\/+$/u, "");
  const target = new URL(safeNext(next, bases.web), base.origin);
  return target.pathname === prefix || target.pathname.startsWith(prefix + "/")
    ? target
    : webAddress(bases, target.href.slice(base.origin.length));
}
