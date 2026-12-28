import { z } from "zod";

import { listTaskOutcomes } from "../../api/tasks";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { browserRead } from "./browser-read";

const querySchema = z.object({
  namespace: liveSlug,
  space: liveSlug,
  cursor: z.string().min(1).optional(),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    ({ namespace, space, cursor }) =>
      call(listTaskOutcomes, {
        namespace,
        space,
        cursor,
        limit: getConfig().lists.rows,
      }),
    "returned_failed",
  );
}
