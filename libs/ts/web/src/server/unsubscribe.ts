import "server-only";

import { unsubscribe as unsubscribeEndpoint } from "../api/notifications";
import { call, newIdempotencyKey, WebApiError } from "./caller";

export type UnsubscribeOutcome = "done" | "invalid" | "unavailable";

/** An unsubscribe token as emails carry it, in unpadded base64url. */
export const unsubscribeToken =
  unsubscribeEndpoint.input.shape.unsubscribe_token;

/** Turns off the category named by a one-click token without using a session. */
export async function unsubscribe(token: string): Promise<UnsubscribeOutcome> {
  try {
    await call(
      unsubscribeEndpoint,
      { unsubscribe_token: token },
      { idempotencyKey: newIdempotencyKey() },
    );
    return "done";
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    if (error.code === "notifications.unsubscribe_token_invalid") {
      return "invalid";
    }
    return "unavailable";
  }
}
