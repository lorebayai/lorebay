import "server-only";

import { headers } from "next/headers.js";

import type { Bases } from "../host";
import { safeNext } from "./safe-next";

export const addressHeader = "x-lorebay-address";
export const namespaceHeader = "x-lorebay-namespace";
/** Set by the proxy on the request whose sign-in the account store would no longer renew. */
export const signInEndedHeader = "x-lorebay-sign-in-ended";
/** Set by the proxy on the request whose refresh returned caller.account_deleted. */
export const accountDeletedHeader = "x-lorebay-account-deleted";
export const inboxDocumentHeader = "x-lorebay-inbox-document";
export const languageHeader = "x-lorebay-language";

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

/** Whether the router asks, not the browser loading a page: Next keeps this Fetch Metadata. */
export function isPageRead(incoming: Headers): boolean {
  return incoming.get("sec-fetch-dest") === "empty";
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
