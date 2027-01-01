import { headers } from "next/headers";

import { WebApiError } from "../../server/caller";
import { logServer } from "../../server/log";
import { currentRequest } from "../../server/request-scope";
import { AccountStoreUnreachable } from "../../server/session";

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

async function requestId(): Promise<string | undefined> {
  const scoped = currentRequest()?.headers.get("x-request-id");
  if (scoped) return scoped;
  try {
    return (await headers()).get("x-request-id") ?? undefined;
  } catch {
    return undefined;
  }
}

export async function readFailure(
  error: unknown,
  validationFields?: readonly string[],
): Promise<Response> {
  if (error instanceof AccountStoreUnreachable) {
    logServer("error", {
      message: "account store unreachable",
      http_request_id: await requestId(),
      status: 503,
      cause: error,
    });
    return emptyResponse(503);
  }
  if (!(error instanceof WebApiError)) {
    // The browser gets a bare 500, so this is the only record of why.
    logServer("error", {
      message: "unexpected server failure",
      http_request_id: await requestId(),
      status: 500,
      cause: error,
    });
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
  if (error.kind === "unreachable") {
    logServer("error", {
      message: "web api unreachable",
      http_request_id: await requestId(),
      status: 503,
      code: error.code,
      cause: error.cause ?? error,
    });
    return emptyResponse(503);
  }
  // The browser gets a bare 502, so this is the only record of why.
  logServer("warn", {
    message: `Web API answered ${String(error.status)}`,
    http_request_id: await requestId(),
    status: 502,
    code: error.code,
    cause: error.cause,
  });
  return emptyResponse(502);
}
