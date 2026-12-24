import { z } from "zod";

import { liveSlug } from "../../live/scope";
import { readFiles } from "../pages/files-read";
import { browserRead } from "./browser-read";

const querySchema = z
  .object({
    namespace: liveSlug,
    space: liveSlug,
    space_id: z.uuid(),
    cursor: z.string().min(1).optional(),
    name: z.string().min(1).optional(),
    task: z.string().min(1).optional(),
    latest: z.literal("1").optional(),
  })
  .strict();

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, readFiles, "files_page");
}
