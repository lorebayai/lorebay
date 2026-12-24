import "server-only";

import { headers } from "next/headers.js";

import type { Bases } from "../host";

export const addressHeader = "x-lorebay-address";
export const namespaceHeader = "x-lorebay-namespace";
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
