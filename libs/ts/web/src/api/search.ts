import { z } from "zod";

import { endpoint } from "./endpoint";

export const searchKinds = [
  "space",
  "goal",
  "task",
  "knowledge",
  "file",
  "request",
] as const;

export type SearchKind = (typeof searchKinds)[number];

export const searchHit = z.object({
  kind: z.enum(searchKinds),
  id: z.string(),
  key: z.string().nullable(),
  path: z.string().nullable(),
  name: z.string(),
  space: z.object({ id: z.string(), slug: z.string(), name: z.string() }),
  space_archived: z.boolean(),
});

export type SearchHit = z.output<typeof searchHit>;

export const searchResults = z.object({
  groups: z.array(
    z.object({
      kind: z.enum(searchKinds),
      items: z.array(searchHit),
      more: z.boolean(),
    }),
  ),
});

export type SearchResults = z.output<typeof searchResults>;

export const searchRecords = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/search",
  input: z.object({
    namespace: z.string(),
    q: z.string(),
    space: z.string().optional(),
  }),
  answer: searchResults,
  surface: "search_by_key",
  caller: "web_session",
});
