import type { z } from "zod";

import type { Surface } from "../../api/discovery";
import { isReleased } from "../../capabilities";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

/** Answers a signed-in browser's read of a surfaced space route, refusing a repeated or invalid parameter. */
export async function browserRead<Schema extends z.ZodObject>(
  request: Request,
  schema: Schema,
  read: (query: z.output<Schema>, reader: string) => Promise<unknown>,
  surface: Surface | readonly Surface[] = "space_pages",
  validationFields?: readonly string[],
): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    const search = new URL(request.url).searchParams;
    if (
      Object.keys(schema.shape).some((name) => search.getAll(name).length > 1)
    )
      return emptyResponse(400);
    const query = schema.safeParse(Object.fromEntries(search));
    if (!query.success) return emptyResponse(400);
    const released = await readReleasedSurfaces();
    const available =
      typeof surface === "string"
        ? isReleased(surface, released)
        : surface.some((entry) => isReleased(entry, released));
    if (!available) return emptyResponse(404);
    const answer = await read(query.data, viewer.userId);
    return answer instanceof Response
      ? answer
      : Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error, validationFields);
  }
}
