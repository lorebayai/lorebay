import { z } from "zod";

import { listKnowledge } from "../../api/knowledge";
import {
  knowledgeSearchCharacters,
  type KnowledgeSearchPage,
} from "../../api/knowledge-search";
import { call, WebApiError } from "../../server/caller";
import { busyResponse } from "./response";

// `max` counts UTF-16 units, so it can't apply Core's cap.
const words = z
  .string()
  .trim()
  .min(1)
  .refine((value) => Array.from(value).length <= knowledgeSearchCharacters);

export const knowledgeSearchQuery = z.object({
  namespace: z.uuid(),
  space: z.uuid(),
  q: words,
  folder: z.string().min(1).optional(),
  cursor: z.string().min(1).optional(),
});

export async function searchKnowledgeEntries(
  request: Request,
  query: z.output<typeof knowledgeSearchQuery>,
): Promise<KnowledgeSearchPage | Response> {
  try {
    const answer = await call(listKnowledge, query, {
      signal: request.signal,
    });
    return {
      hits: answer.items.flatMap(({ id, path, name, summary, snippet }) =>
        id ? [{ id, path, name, text: snippet ?? summary ?? "" }] : [],
      ),
      next: answer.next_cursor,
    };
  } catch (error) {
    const busy = error instanceof WebApiError && busyResponse(error);
    if (busy) return busy;
    throw error;
  }
}
