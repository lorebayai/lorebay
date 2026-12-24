/** The value or refusal returned to the browser by a Server Action. */
export type ActionResult<T = undefined> =
  { ok: true; value: T } | { ok: false; code: string; detail?: string };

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

/** Whether a status says the server didn't answer: proxies number theirs above 500, without limit. */
export function isUnansweredStatus(status: number) {
  return status > 500;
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

/** What a write that threw shows; only for writes that keep their idempotency key until answered. */
export function thrownWrite(error: unknown) {
  return isDroppedConnection(error)
    ? { kind: "refused" as const, message: connectionMissing }
    : { kind: "unknown" as const };
}
