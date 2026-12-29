import { z } from "zod";

import { fileSearchQuerySchema } from "../../api/files";
import { readFiles } from "../pages/files-read";
import { browserRead } from "./browser-read";

const querySchema = z
  .object({
    namespace: z.uuid(),
    space: z.uuid(),
    cursor: z.string().min(1).optional(),
    name: z.string().min(1).optional(),
    task: z.string().min(1).optional(),
    q: fileSearchQuerySchema.optional(),
    sort: z.enum(["best", "newest"]).optional(),
    checkAgent: z.literal("1").optional(),
  })
  .strict();

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, readFiles, "files_page", [
    "q",
    "sort",
    "group",
    "task",
    "name",
  ]);
}
