import { z } from "zod";

import { searchRecords } from "../../api/search";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug.optional(),
  q: z.string().min(1).max(200),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    (query) => call(searchRecords, query),
    ["search_by_key", "search_by_name"],
  );
}
