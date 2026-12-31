import { z } from "zod";

import { readHealthPageSkippingWaitingOnly } from "../../server/knowledge-health";
import { browserRead } from "./browser-read";

const querySchema = z
  .object({
    namespace: z.uuid(),
    space: z.uuid(),
    folder: z.string().min(1).optional(),
    cursor: z.string().min(1).optional(),
  })
  .strict();

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, (query, reader) =>
    readHealthPageSkippingWaitingOnly({
      namespaceId: query.namespace,
      spaceId: query.space,
      folder: query.folder,
      cursor: query.cursor,
    }).then((health) => ({ ...health, reader })),
  );
}
