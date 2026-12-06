import { getNamespace } from "../../api/namespaces";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability, readFrameCounts } from "../../server/frame-counts";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const namespace = liveSlug.safeParse(query.get("namespace"));
    if (!namespace.success) return emptyResponse(400);

    const record = await call(getNamespace, { namespace: namespace.data });
    const availability = frameAvailability(await readDiscovery(), {
      ...record,
      permissions: new Set(record.permissions),
    });
    const counts = await readFrameCounts(record.slug, availability);
    return Response.json(counts, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
