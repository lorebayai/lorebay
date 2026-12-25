import { z } from "zod";

import { listNamespaces } from "../../api/namespaces";
import { getNamespace } from "../../api/namespaces";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability, readFrameCounts } from "../../server/frame-counts";
import { readNamespaces } from "../../server/namespace";
import { getViewer, sessionRefusalCodes } from "../../server/session";
import { requestLocale } from "../../server/request-locale";
import {
  busyResponse,
  emptyResponse,
  privateHeaders,
  readFailure,
} from "./response";

const switcherSpaces = z.array(z.uuid()).min(1).max(100);

export async function GET(request: Request): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const reader = query.get("reader");
    if (reader !== null && reader !== viewer.userId) return emptyResponse(401);
    if (!query.has("namespace") && reader !== null) {
      await call(listNamespaces, { limit: 1 });
      return emptyResponse(204);
    }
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
    if (error instanceof WebApiError && error.kind === "problem") {
      if (sessionRefusalCodes.has(error.code)) return emptyResponse(401);
      const busy = busyResponse(error);
      if (busy) return busy;
      if (error.status === 403) return emptyResponse(403);
    }
    return readFailure(error);
  }
}
