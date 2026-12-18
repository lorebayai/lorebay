import "server-only";

import { requestAddress } from "../../server/address";
import { WebApiError, type WebApiFieldError } from "../../server/caller";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import type { ActionResult } from "../../shell/action-result";

/** Runs an action's work: a refusal becomes its answer, and an ended session leaves the page. */
export async function answerAction<T>(
  run: () => Promise<T>,
  unavailable: string,
): Promise<
  ActionResult<T> & {
    fieldErrors?: WebApiFieldError[];
    suggestion?: string;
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
      };
    if (!(error instanceof WebApiError)) throw error;
    if (error.kind !== "problem" || error.status >= 500)
      return {
        ok: false,
        code: "unavailable",
        detail: error.detail ?? unavailable,
      };
    return {
      ok: false,
      code: error.code,
      detail: error.detail,
      fieldErrors: error.fieldErrors,
      ...(error.suggestion !== undefined && { suggestion: error.suggestion }),
    };
  }
}
