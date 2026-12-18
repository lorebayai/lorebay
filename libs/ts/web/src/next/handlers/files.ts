import { z } from "zod";

import { listSpaceFiles } from "../../api/files";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";

const querySchema = z
  .object({
    namespace: liveSlug,
    space: liveSlug,
    cursor: z.string().min(1).optional(),
    name: z.string().min(1).optional(),
    task: z.string().min(1).optional(),
  })
  .strict();

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    (query) => call(listSpaceFiles, { ...query, limit: 50 }),
    "files_page",
  );
}
