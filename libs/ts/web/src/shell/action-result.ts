import type { Translate } from "@lorebay/ui/messages";

import type { WebMessageKey } from "../../messages";

/**
 * Server Action value or refusal; `detail` holds English when `messageKey` is set.
 * A Host passes its own message keys as `K`.
 */
export type ActionResult<T = undefined, K extends string = WebMessageKey> =
  | { ok: true; value: T }
  | {
      ok: false;
      code: string;
      detail?: string;
      messageCode?: string;
      messageKey?: K;
    };

/** Makes the UUIDv7 idempotency key for one submission. */
export function newIdempotencyKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  const view = new DataView(bytes.buffer);
  const timestamp = Date.now();
  view.setUint16(0, Math.floor(timestamp / 2 ** 32));
  view.setUint32(2, timestamp % 2 ** 32);
  view.setUint8(6, (view.getUint8(6) & 0x0f) | 0x70);
  view.setUint8(8, (view.getUint8(8) & 0x3f) | 0x80);
  const hex = Array.from(bytes, (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export const connectionMissing =
  "You appear to be offline. Reconnect and try again.";
export const connectionMissingKey =
  "web.shell.actionResult.offline" as const satisfies WebMessageKey;
export const noAnswer = "No answer came back. It may have been saved.";
export const noAnswerKey =
  "web.shell.actionResult.noAnswer" as const satisfies WebMessageKey;
export const signInUnreachableKey =
  "web.shell.actionResult.signInUnreachable" as const satisfies WebMessageKey;

export const draftSignedOutKey =
  "web.shell.stateView.draftSignedOut" as const satisfies WebMessageKey;

export class SessionEndedError extends Error {}

/** A refusal's words: the web's own by key, an API refusal's as the server wrote it. */
export function refusalText(
  t: Translate,
  refusal: {
    messageKey?: Parameters<Translate>[0];
    detail?: string;
    message?: string;
  },
) {
  return (
    (refusal.messageKey && t(refusal.messageKey, { brand: t("brand") })) ||
    (refusal.detail ?? refusal.message)
  );
}

/** Whether a status says the server didn't answer: a proxy numbers its own from 502 up. */
export function isUnansweredStatus(status: number) {
  return status >= 502;
}

export function isDroppedConnection(error: unknown) {
  return (
    (error instanceof TypeError &&
      /^(?:failed to fetch|fetch failed|load failed|network(?:error| error))/i.test(
        error.message,
      )) ||
    (error instanceof DOMException && error.name === "NetworkError")
  );
}

/** Whether the browser itself reports no network connection. */
export function isBrowserOffline() {
  return typeof navigator !== "undefined" && !navigator.onLine;
}

/** Answer for a dropped write: offline only when the browser reports no connection. */
export function droppedWrite() {
  return isBrowserOffline()
    ? {
        kind: "refused" as const,
        message: connectionMissing,
        messageKey: connectionMissingKey,
      }
    : {
        kind: "unknown" as const,
        message: noAnswer,
        messageKey: noAnswerKey,
      };
}

/** What a write that threw shows; only for writes that keep their idempotency key until answered. */
export function thrownWrite(error: unknown) {
  if (error instanceof SessionEndedError)
    return {
      kind: "refused" as const,
      message: error.message,
      messageKey: draftSignedOutKey,
    };
  return isDroppedConnection(error)
    ? droppedWrite()
    : { kind: "unknown" as const };
}
