import "server-only";

import type { WebMessageKey } from "../../../messages";
import { requestAddress } from "../../server/address";
import { WebApiError, type WebApiFieldError } from "../../server/caller";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import {
  signInUnreachableKey,
  type ActionResult,
} from "../../shell/action-result";

/** Runs an action's work: a refusal becomes its answer, and an ended session leaves the page. */
export async function answerAction<T, K extends string = never>(
  run: () => Promise<T>,
  unavailable: string | { detail?: string; messageKey: K },
  keepProblemCode?: string,
): Promise<
  ActionResult<T, NoInfer<K> | WebMessageKey> & {
    status?: number;
    fieldErrors?: WebApiFieldError[];
    suggestion?: string;
    requestKey?: string;
    retryAfter?: string;
  }
> {
  try {
    return { ok: true, value: await run() };
  } catch (error) {
    endSessionOnRefusal(error, await requestAddress());
    if (error instanceof AccountStoreUnreachable)
      return {
        ok: false,
        code: "unavailable",
        detail: "Lorebay couldn't reach sign-in. Try again.",
        messageKey: signInUnreachableKey,
      };
    if (!(error instanceof WebApiError)) throw error;
    if (
      error.kind !== "problem" ||
      (error.status >= 500 && error.code !== keepProblemCode)
    )
      return {
        ok: false,
        code: "unavailable",
        status: error.status,
        ...(error.detail !== undefined
          ? { detail: error.detail }
          : typeof unavailable === "string"
            ? { detail: unavailable }
            : unavailable),
      };
    const messageCode =
      typeof error.members?.message_code === "string"
        ? error.members.message_code
        : undefined;
    const requestKey =
      typeof error.members?.request_key === "string"
        ? error.members.request_key
        : undefined;
    return {
      ok: false,
      code: error.code,
      status: error.status,
      detail: error.detail,
      fieldErrors: error.fieldErrors,
      ...(error.messageKey !== undefined && { messageKey: error.messageKey }),
      ...(messageCode !== undefined && { messageCode }),
      ...(error.suggestion !== undefined && { suggestion: error.suggestion }),
      ...(requestKey !== undefined && { requestKey }),
      ...(error.retryAfter !== undefined && { retryAfter: error.retryAfter }),
    };
  }
}
