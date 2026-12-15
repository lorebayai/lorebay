import "server-only";

import { notFound } from "next/navigation";

import { WebApiError } from "../../server/caller";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";

/** Runs a page's gate and reads: refusals answer the generic page, outages a failed state. */
export async function guardedRead<T>(
  address: string,
  read: () => Promise<T>,
): Promise<{ kind: "ready"; value: T } | { kind: "failed"; detail?: string }> {
  try {
    return { kind: "ready", value: await read() };
  } catch (error) {
    endSessionOnRefusal(error, address);
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.code === "not_found.generic" ||
        error.code === "validation.failed" ||
        error.status === 403)
    )
      notFound();
    if (!isOutage(error)) throw error;
    return {
      kind: "failed",
      detail: error instanceof WebApiError ? error.detail : undefined,
    };
  }
}

function isOutage(error: unknown): boolean {
  return (
    error instanceof AccountStoreUnreachable ||
    (error instanceof WebApiError &&
      (error.kind !== "problem" || error.status >= 500 || error.status === 429))
  );
}
