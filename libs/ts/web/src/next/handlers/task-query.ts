import { z } from "zod";

import { taskRef } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug,
  task: taskRef,
  cursor: z.string().min(1).optional(),
});

/** Answers one page of a task's record to a signed-in browser. */
export async function taskPage(
  request: Request,
  read: (query: z.output<typeof querySchema>) => Promise<unknown>,
): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const search = new URL(request.url).searchParams;
    if (
      Object.keys(querySchema.shape).some(
        (name) => search.getAll(name).length > 1,
      )
    )
      return emptyResponse(400);
    const query = querySchema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);
    if (!isReleased("space_pages", await readReleasedSurfaces()))
      return emptyResponse(404);
    return Response.json(await read(query.data), { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
