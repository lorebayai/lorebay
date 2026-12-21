import { setTimeout as sleep } from "node:timers/promises";

import {
  markNamespaceSeen,
  markSpaceSeen,
  seenMarkRequest,
} from "../../api/catch-up";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { newIdempotencyKey } from "../../shell/action-result";
import { emptyResponse, privateHeaders, readFailure } from "./response";

function retryAfterMs(value: string | undefined, now: number): number {
  if (value === undefined) return 1000;
  if (/^\d+$/u.test(value)) return Number(value) * 1000;
  const at = Date.parse(value);
  return Number.isNaN(at) ? 1000 : Math.max(0, at - now);
}

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);

  // The mark and its retry must both fit below the web proxy's 30-second limit.
  const deadline = Date.now() + 25_000;
  try {
    if (!(await getViewer())) return emptyResponse(401);
    if (!isReleased("seen_state", await readReleasedSurfaces()))
      return emptyResponse(404);
    const body: unknown = await request.json().catch(() => undefined);
    const parsed = seenMarkRequest.safeParse(body);
    if (!parsed.success) return emptyResponse(400);

    const input = parsed.data;
    for (let attempt = 0; attempt < 2; attempt++) {
      const remaining = deadline - Date.now();
      if (remaining < 2000) break;
      try {
        const options = {
          idempotencyKey: newIdempotencyKey(),
          timeoutMs: Math.min(12_000, remaining),
        };
        const answer =
          "space" in input
            ? await call(markSpaceSeen, input, options)
            : await call(markNamespaceSeen, input, options);
        return Response.json(answer, { headers: privateHeaders });
      } catch (error) {
        if (
          attempt !== 0 ||
          !(error instanceof WebApiError) ||
          error.status !== 503
        )
          throw error;
        const now = Date.now();
        const headroom = deadline - now - 2000;
        if (headroom < 0) throw error;
        await sleep(Math.min(retryAfterMs(error.retryAfter, now), headroom));
      }
    }
    return emptyResponse(503);
  } catch (error) {
    if (error instanceof WebApiError && error.status === 503)
      return emptyResponse(503);
    return readFailure(error);
  }
}
