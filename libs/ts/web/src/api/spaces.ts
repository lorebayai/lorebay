import { z } from "zod";

import { endpoint, type Endpoint } from "./endpoint";

export const spaceRole = z.enum(["owner", "admin", "contributor", "viewer"]);
const visibility = z.enum(["open", "private"]);
const discoveryCounts = z.strictObject({
  people: z.number().int().nonnegative(),
  agents: z.number().int().nonnegative(),
});
const memberCounts = z.object({
  ...discoveryCounts.shape,
  by_role: z.object({
    owner: z.number().int().nonnegative(),
    admin: z.number().int().nonnegative(),
    contributor: z.number().int().nonnegative(),
    viewer: z.number().int().nonnegative(),
  }),
  tasks: z.number().int().nonnegative(),
  knowledge: z.number().int().nonnegative(),
  files: z.number().int().nonnegative(),
});
export const foundSpace = z.strictObject({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  visibility,
});
export const openSpace = foundSpace.extend({
  visibility: z.literal("open"),
  about: z.string().nullable(),
  counts: discoveryCounts,
});
export const memberSpace = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  role: spaceRole,
  visibility: visibility.nullable(),
  about: z.string().nullable(),
  counts: memberCounts,
});

export const listSpaces = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    view: z.literal("archived").optional(),
    q: z.string().optional(),
    visibility: visibility.optional(),
  }),
  answer: z.object({
    items: z.array(z.union([memberSpace, openSpace, foundSpace])),
    next_cursor: z.string().nullable(),
  }),
  surface: "web_api",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export type ListedSpace = z.output<typeof listSpaces.answer>["items"][number];
export type MemberSpace = z.output<typeof memberSpace>;

export function isMemberSpace(space: ListedSpace): space is MemberSpace {
  return "role" in space;
}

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
