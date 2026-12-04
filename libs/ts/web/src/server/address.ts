import "server-only";

import { headers } from "next/headers";

import type { Bases } from "../host";

export const addressHeader = "x-lorebay-address";
export const namespaceHeader = "x-lorebay-namespace";

/** Returns the path and query set by the proxy for the current page. */
export async function requestAddress(): Promise<string> {
  return (await headers()).get(addressHeader) ?? "/";
}

/** Builds an address under the host's configured web base. */
export function webAddress(bases: Bases, path: string): URL {
  return new URL(bases.web.replace(/\/+$/, "") + path);
}
