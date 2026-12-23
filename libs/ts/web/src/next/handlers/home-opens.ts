import { z } from "zod";

import { addHomeOpen, homeOpenKinds } from "../../api/home";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { newIdempotencyKey } from "../../shell/action-result";
import { emptyResponse, readFailure } from "./response";

const opened = z.strictObject({
  namespace: liveSlug,
  kind: z.enum(homeOpenKinds),
});

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);
  try {
    if (!(await getViewer())) return emptyResponse(401);
    if (!isReleased("home", await readReleasedSurfaces()))
      return emptyResponse(404);
    const parsed = opened.safeParse(
      await request.json().catch(() => undefined),
    );
    if (!parsed.success) return emptyResponse(400);
    await call(addHomeOpen, parsed.data, {
      idempotencyKey: newIdempotencyKey(),
    });
    return emptyResponse(204);
  } catch (error) {
    return readFailure(error);
  }
}
