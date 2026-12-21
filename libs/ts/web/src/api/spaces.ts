import { z } from "zod";

import { endpoint, type Endpoint } from "./endpoint";

const role = z.enum(["owner", "admin", "contributor", "viewer"]);
const spaceCounts = z.object({
  people: z.number().int().nonnegative(),
  agents: z.number().int().nonnegative(),
  knowledge: z.number().int().nonnegative(),
});
const listedSpace = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  role: role.nullish(),
  visibility: z.enum(["open", "private"]).nullish(),
  about: z.string().nullish(),
  counts: spaceCounts.nullish(),
});

export const listSpaces = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    view: z.literal("archived").optional(),
  }),
  answer: z.object({
    items: z
      .array(listedSpace)
      .transform((items) =>
        items.flatMap(({ id, slug, name, role, about, counts, visibility }) =>
          role == null
            ? []
            : [{ id, slug, name, role, about, counts, visibility }],
        ),
      ),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type ListedSpace = z.output<typeof listSpaces.answer>["items"][number];

export const createSpace = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    name: z.string(),
    slug: z.string(),
  }),
  answer: z.object({
    id: z.string(),
    slug: z.string(),
    name: z.string(),
  }),
  surface: "web_api",
  caller: "web_session",
});
