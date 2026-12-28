import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { searchRecords } from "../../api/search";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { requestLocale } from "../../server/request-locale";
import { browserRead } from "./browser-read";
import {
  knowledgeSearchQuery,
  searchKnowledgeEntries,
} from "./knowledge-search";
import { busyResponse, emptyResponse } from "./response";

const querySchema = z.object({
  namespace: liveSlug,
  space: z.uuid().optional(),
  q: z.string().trim().min(1).max(200),
});

async function search(
  request: Request,
  { namespace, space, q }: z.output<typeof querySchema>,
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
    const busy = busyResponse(error);
    if (busy) return busy;
    throw error;
  }
}

export function GET(request: Request): Promise<Response> {
  // One route serves both searches, so a Host mounts nothing new.
  if (new URL(request.url).searchParams.get("in") === "knowledge")
    return browserRead(
      request,
      knowledgeSearchQuery,
      (query) => searchKnowledgeEntries(request, query),
      "knowledge_search",
    );
  return browserRead(request, querySchema, (query) => search(request, query), [
    "search_by_key",
    "search_by_name",
  ]);
}
