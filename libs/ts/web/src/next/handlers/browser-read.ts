import type { z } from "zod";

import type { Discovery, Surface } from "../../api/discovery";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { readDiscovery } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

type ReadSurfaces = Surface | readonly Surface[];

/** Answers a signed-in browser's read of a surfaced space route, refusing a repeated or invalid parameter. */
export async function browserRead<Schema extends z.ZodObject>(
  request: Request,
  schema: Schema,
  read: (
    query: z.output<Schema>,
    reader: string,
    context: { discovery: Discovery; released: ReadonlySet<string> },
  ) => Promise<unknown>,
  surface:
    ReadSurfaces | ((query: z.output<Schema>) => ReadSurfaces) = "space_pages",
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
    const discovery = await readDiscovery();
    const released = releasedSurfaces(discovery);
    const required =
      typeof surface === "function" ? surface(query.data) : surface;
    const available =
      typeof required === "string"
        ? isReleased(required, released)
        : required.some((entry) => isReleased(entry, released));
    if (!available) return emptyResponse(404);
    const answer = await read(query.data, viewer.userId, {
      discovery,
      released,
    });
    return answer instanceof Response
      ? answer
      : Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error, validationFields);
  }
}
