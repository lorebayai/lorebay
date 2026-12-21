import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";

import {
  markNamespaceSeen,
  markSpaceSeen,
  seenMarkRequest,
} from "../../api/catch-up";
import { liveSlug } from "../../live/scope";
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

const batch = z.strictObject({
  namespace: liveSlug,
  positions: z
    .array(
      z.strictObject({
        as_of: z.string().min(1),
        cards: z
          .array(z.strictObject({ card: z.uuid(), space: liveSlug }))
          .min(1)
          .max(100),
      }),
    )
    .min(1)
    .max(100),
});

function stalePosition(error: unknown) {
  return (
    error instanceof WebApiError &&
    error.status === 422 &&
    error.code === "validation.failed" &&
    error.fieldErrors?.some(({ field }) => field === "as_of")
  );
}

async function write(
  input: z.output<typeof seenMarkRequest>,
  deadline: number,
  started = Date.now(),
) {
  const idempotencyKey = newIdempotencyKey();
  for (let attempt = 0; attempt < 2; attempt++) {
    const remaining = deadline - (attempt === 0 ? started : Date.now());
    if (remaining < 2000) break;
    try {
      const options = {
        idempotencyKey,
        timeoutMs: Math.min(12_000, remaining),
      };
      return "space" in input
        ? await call(markSpaceSeen, input, options)
        : await call(markNamespaceSeen, input, options);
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
  throw new WebApiError(503, "server.timeout", "problem");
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
    const batchInput = batch.safeParse(body);
    if (batchInput.success) {
      const { namespace, positions } = batchInput.data;
      const marks = positions.flatMap(({ as_of, cards }) =>
        cards.map(({ space, card }) => ({
          namespace,
          space,
          mark: { kind: "card" as const, card, as_of, mutes: "apply" as const },
        })),
      );
      if (marks.length > 100) return emptyResponse(400);
      const results: (boolean | "stale_position")[] = [];
      while (results.length < marks.length) {
        const started = Date.now();
        if (deadline - started < 2000) break;
        const group = marks.slice(results.length, results.length + 4);
        const outcomes = await Promise.allSettled(
          group.map((mark) => write(mark, deadline, started)),
        );
        for (const outcome of outcomes) {
          results.push(
            outcome.status === "fulfilled"
              ? true
              : stalePosition(outcome.reason)
                ? "stale_position"
                : false,
          );
        }
      }
      const unattempted = marks
        .slice(results.length)
        .map((_, index) => results.length + index);
      return Response.json(
        unattempted.length ? { results, unattempted } : results,
        { headers: privateHeaders },
      );
    }
    const parsed = seenMarkRequest.safeParse(body);
    if (!parsed.success) return emptyResponse(400);
    return Response.json(await write(parsed.data, deadline), {
      headers: privateHeaders,
    });
  } catch (error) {
    if (stalePosition(error)) return emptyResponse(422);
    if (error instanceof WebApiError && error.status === 503)
      return emptyResponse(503);
    return readFailure(error);
  }
}
