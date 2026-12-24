import { z } from "zod";

import { openPersonRequest } from "../../api/requests";
import { openTask, taskId } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, readFailure } from "./response";

const item = z.union([
  z.strictObject({ namespace: liveSlug, request: z.uuid() }),
  z.strictObject({ namespace: liveSlug, task: taskId }),
]);
const openingId = z.uuid({ version: "v7" });

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);
  try {
    if (!(await getViewer())) return emptyResponse(401);
    if (!isReleased("opened_signal", await readReleasedSurfaces()))
      return emptyResponse(501);
    const body = item.safeParse(await request.json().catch(() => undefined));
    const opening = openingId.safeParse(request.headers.get("Idempotency-Key"));
    if (!body.success || !opening.success) return emptyResponse(400);
    const read = { ...body.data, opening: opening.data };
    await ("task" in read
      ? call(openTask, read)
      : call(openPersonRequest, read));
    return emptyResponse(204);
  } catch (error) {
    // The browser resends on 503 and drops a 501.
    if (
      error instanceof WebApiError &&
      (error.status === 501 || error.status === 503)
    )
      return emptyResponse(error.status);
    return readFailure(error);
  }
}
