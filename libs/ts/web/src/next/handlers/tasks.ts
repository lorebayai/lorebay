import { z } from "zod";

import { listTasks, taskGroupNames, taskStates } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { apiInput, tasksQuery } from "../pages/tasks-data";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug,
  group: z.enum(taskGroupNames),
  cursor: z.string().min(1).optional(),
  q: z.string().optional(),
  agent: z.string().optional(),
  person: z.string().optional(),
  state: z.enum(taskStates).optional(),
  own: z.literal("1").optional(),
});

export async function GET(request: Request): Promise<Response> {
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
    const { namespace, space, group, cursor } = query.data;
    const answer = await call(listTasks, {
      namespace,
      space,
      group,
      cursor,
      ...apiInput(tasksQuery(query.data)),
    });
    return Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
