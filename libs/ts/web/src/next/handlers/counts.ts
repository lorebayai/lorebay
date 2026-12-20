import { getNamespace } from "../../api/namespaces";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability, readFrameCounts } from "../../server/frame-counts";
import { readNamespaces } from "../../server/namespace";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const namespace = liveSlug.safeParse(query.get("namespace"));
    if (!namespace.success) return emptyResponse(400);

    const namespaceId = query.get("namespace_id");
    const record = await call(getNamespace, {
      namespace: namespace.data,
    }).catch(async (error: unknown) => {
      if (
        namespaceId &&
        error instanceof WebApiError &&
        error.code === "not_found.generic" &&
        (await readNamespaces()).some(
          ({ id, slug }) => id === namespaceId && slug !== namespace.data,
        )
      )
        return null;
      throw error;
    });
    // A rename invalidates the counts address while the viewer still belongs to the org.
    if (!record) return emptyResponse(204);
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
