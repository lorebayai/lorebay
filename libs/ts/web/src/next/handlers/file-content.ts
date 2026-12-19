import { z } from "zod";

import { readFileContent } from "../../api/objects";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { stream } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug,
  file: z.string().min(1),
  v: z.coerce.number().int().positive().optional(),
});

const FORWARDED_HEADERS = [
  "Content-Type",
  "Content-Disposition",
  "Content-Length",
  "Accept-Ranges",
  "Content-Range",
] as const;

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
    const range = request.headers.get("range")?.trim() || undefined;
    const upstream = await stream(readFileContent, query.data, request, {
      range,
    });
    if (!upstream.body) return emptyResponse(502);
    const headers = new Headers({
      ...privateHeaders,
      "X-Content-Type-Options": "nosniff",
      "Content-Security-Policy": "sandbox",
    });
    for (const name of FORWARDED_HEADERS) {
      const value = upstream.headers.get(name);
      if (value) headers.set(name, value);
    }
    return new Response(upstream.body, {
      status: upstream.status,
      headers,
    });
  } catch (error) {
    return readFailure(error);
  }
}
