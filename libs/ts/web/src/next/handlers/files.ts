import { z } from "zod";

import { fileSearchSortSchema } from "../../api/files";
import { knowledgeSearchCharacters } from "../../api/knowledge-search";
import { liveSlug } from "../../live/scope";
import { readFiles, searchFiles } from "../pages/files-read";
import { browserRead } from "./browser-read";

// `max` counts UTF-16 units, so it can't apply Core's cap.
const words = z
  .string()
  .trim()
  .min(1)
  .refine((value) => Array.from(value).length <= knowledgeSearchCharacters);

const querySchema = z
  .object({
    namespace: liveSlug,
    space: z.uuid(),
    cursor: z.string().min(1).optional(),
    name: z.string().min(1).optional(),
    task: z.string().min(1).optional(),
    latest: z.literal("1").optional(),
    q: words.optional(),
    sort: fileSearchSortSchema.optional(),
  })
  .strict()
  .refine((query) => !(query.q !== undefined && query.latest !== undefined));

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    ({ q, sort, ...query }) =>
      q !== undefined ? searchFiles({ ...query, q, sort }) : readFiles(query),
    (query) => (query.q !== undefined ? "file_search" : "files_page"),
  );
}
