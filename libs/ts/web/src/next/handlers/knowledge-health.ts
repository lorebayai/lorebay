import { z } from "zod";

import { knowledgeFlagCodes } from "../../api/knowledge";
import { readKnowledgeHealthData } from "../../server/knowledge-health";
import { browserRead } from "./browser-read";

const querySchema = z.object({
  namespace: z.uuidv7(),
  space: z.uuidv7(),
  flag: z.enum(knowledgeFlagCodes).optional(),
  folder: z.string().min(1).optional(),
  cursor: z.string().min(1).optional(),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(request, querySchema, (query, reader) =>
    readKnowledgeHealthData({
      namespaceId: query.namespace,
      spaceId: query.space,
      flag: query.flag,
      folder: query.folder,
      cursor: query.cursor,
    }).then((data) => ({ ...data, reader })),
  );
}
