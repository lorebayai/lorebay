import "server-only";

import { AsyncLocalStorage } from "node:async_hooks";

import type { SessionCookies } from "./session-cookie";

interface RequestScope {
  readonly headers: Headers;
  readonly cookies: SessionCookies;
  readonly trustedHops?: number;
}

const requestScope = new AsyncLocalStorage<RequestScope>();

/** Supplies request values to adapter calls made outside a Next request. */
export function withRequest<T>(scope: RequestScope, run: () => T): T {
  return requestScope.run(scope, run);
}

export function currentRequest(): RequestScope | undefined {
  return requestScope.getStore();
}
