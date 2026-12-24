import { AccountStoreUnreachable } from "../../server/session";
import { WebApiError } from "../../server/caller";

export const privateHeaders = { "Cache-Control": "private, no-store" };

export function emptyResponse(status: number): Response {
  return new Response(null, { status, headers: privateHeaders });
}

/** Passes a busy Web API's answer on with its `Retry-After`; nothing for another failure. */
export function busyResponse(error: unknown): Response | undefined {
  if (!(error instanceof WebApiError)) return;
  if (error.status !== 503 && error.status !== 429) return;
  const headers = new Headers(privateHeaders);
  if (error.retryAfter) headers.set("Retry-After", error.retryAfter);
  return new Response(null, { status: error.status, headers });
}

export function readFailure(
  error: unknown,
  validationFields?: readonly string[],
): Response {
  if (error instanceof AccountStoreUnreachable) return emptyResponse(503);
  if (!(error instanceof WebApiError)) {
    // The browser gets a bare 500, so this is the only record of why.
    console.error("500:", error);
    return emptyResponse(500);
  }

  if (error.code === "not_found.generic") return emptyResponse(404);
  if (error.status === 401) return emptyResponse(401);
  if (error.status === 422 && error.code === "validation.failed") {
    const field = error.fieldErrors?.find(({ field }) =>
      validationFields?.includes(field),
    )?.field;
    if (field)
      return Response.json({ field }, { status: 422, headers: privateHeaders });
  }
  if (error.kind === "unreachable") return emptyResponse(503);
  // The browser gets a bare 502, so this is the only record of why.
  console.warn(
    `502: the Web API answered ${String(error.status)} ${error.code}`,
  );
  return emptyResponse(502);
}
