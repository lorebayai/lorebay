import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability, readFrameCounts } from "../../server/frame-counts";
import { readNamespaces } from "../../server/namespace";
import { getViewer } from "../../server/session";
import { requestLocale } from "../../server/request-locale";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const switcherSpaces = z.array(z.uuid()).min(1).max(100);

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const namespace = liveSlug.safeParse(query.get("namespace"));
    if (!namespace.success) return emptyResponse(400);
    const spaces = query.getAll("spaces");
    const checked =
      spaces.length === 0
        ? undefined
        : switcherSpaces.safeParse(spaces.flatMap((value) => value.split(",")));
    if (checked && !checked.success) return emptyResponse(400);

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
    const availability = frameAvailability(
      await readDiscovery(),
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    const counts = await readFrameCounts(
      record.slug,
      availability,
      checked?.data,
    );
    return Response.json(counts, { headers: privateHeaders });
  } catch (error) {
    return readFailure(error);
  }
}
