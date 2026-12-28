import { z } from "zod";

// Core refuses a longer keyword, counted in code points.
export const knowledgeSearchCharacters = 200;

/** One page of a space's Knowledge search, as the page's own route answers it. */
export const knowledgeSearchPage = z.object({
  hits: z.array(
    z.object({
      id: z.string(),
      path: z.string(),
      name: z.string(),
      text: z.string(),
    }),
  ),
  next: z.string().nullable(),
});

export type KnowledgeSearchPage = z.output<typeof knowledgeSearchPage>;

export type KnowledgeSearchHit = KnowledgeSearchPage["hits"][number];
