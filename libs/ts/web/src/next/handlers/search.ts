import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { searchRecords } from "../../api/search";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { readNamespaces } from "../../server/namespace";
import { requestLocale } from "../../server/request-locale";
import { browserRead } from "./browser-read";
import { emptyResponse, privateHeaders } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  namespace_id: z.uuid().optional(),
  space: z.uuid().optional(),
  q: z.string().trim().min(1).max(200),
});

async function search(
  request: Request,
  { namespace, namespace_id, space, q }: z.output<typeof querySchema>,
) {
  try {
    const record = await call(getNamespace, { namespace });
    const { restrictedTo } = frameAvailability(
      await readDiscovery(),
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    // A role held to some pages has no search over records.
    if (restrictedTo != null) return emptyResponse(404);
    return await call(
      searchRecords,
      { namespace, space, q },
      { signal: request.signal },
    );
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    if (error.status === 503 || error.status === 429) {
      const headers = new Headers(privateHeaders);
      if (error.retryAfter) headers.set("Retry-After", error.retryAfter);
      return new Response(null, { status: error.status, headers });
    }
    // A rename leaves the page's address behind while the viewer still belongs to the org.
    if (
      namespace_id &&
      error.code === "not_found.generic" &&
      (await readNamespaces()).some(
        ({ id, slug }) => id === namespace_id && slug !== namespace,
      )
    )
      return emptyResponse(204);
    throw error;
  }
}

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, (query) => search(request, query), [
    "search_by_key",
    "search_by_name",
  ]);
}
